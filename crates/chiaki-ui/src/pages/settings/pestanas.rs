//! Extra (rediseño): las pestañas de Ajustes (Stream, Imagen, Control, Audio, Capturadora,
//! Clips y OBS, Cuentas y Apariencia), lo básico de cada una y lo que solo tienen ellas: los
//! modos de Stream, las tarjetas de Cuentas y las capturadoras conectadas.
//!
//! Las secciones siguen saliendo de las categorías de antes (`general`, `video`…); aquí solo se
//! decide en qué pestaña va cada una y si es de «Lo básico» o de «Opciones avanzadas». Una
//! sección que no está en [`UBICACION`] va a la pestaña de su categoría, en avanzadas: así no se
//! pierde ninguna opción, solo cambia de sitio.

use chiaki_i18n::t;
use chiaki_settings::settings::{Codec, FpsPreset, ResolutionPreset, Settings};
use gpui::{
    div, prelude::FluentBuilder as _, px, AnyElement, Context, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled,
};

use crate::app::AppShell;
use crate::components::{Button, ButtonVariant, Dialog, DialogButton, ToastData, ToastKind};
use crate::icons;
use crate::theme;

use super::{custom_row, mutate_state, Section, SettingsUiState};

/// Las pestañas, en orden (ids internos).
pub const PESTANAS: [&str; 9] = [
    "stream",
    "imagen",
    "control",
    "audio",
    "capturadora",
    "clips",
    "cuentas",
    "apariencia",
    // Extra: solo tiene lo suyo (ver [`propias`]).
    "extensiones",
];

pub(crate) fn nombre(i: usize) -> &'static str {
    match PESTANAS.get(i).copied().unwrap_or("stream") {
        "stream" => t!("ajustes.stream"),
        "imagen" => t!("ajustes.imagen"),
        "control" => t!("ajustes.control"),
        "audio" => t!("ajustes.audio"),
        "capturadora" => t!("ajustes.capturadora"),
        "clips" => t!("ajustes.clips"),
        "cuentas" => t!("ajustes.cuentas"),
        "extensiones" => t!("extensiones.pestana"),
        _ => t!("ajustes.apariencia"),
    }
}

/// ¿Se muestra la pestaña `i`? La capturadora, solo donde hay visor (Windows y Linux).
pub(crate) fn visible(i: usize) -> bool {
    cfg!(any(windows, target_os = "linux")) || PESTANAS.get(i).copied() != Some("capturadora")
}

fn indice(id: &str) -> usize {
    PESTANAS.iter().position(|p| *p == id).unwrap_or(0)
}

/// La pestaña de cada categoría de antes (para lo que no está en [`UBICACION`]).
pub(crate) fn de_categoria(cat: &str) -> usize {
    indice(match cat {
        "General" | "Stream" => "stream",
        "Video" => "imagen",
        "Audio & Latency" => "audio",
        "Controls" => "control",
        "Consoles" | "PSN & Network" => "cuentas",
        _ => "apariencia",
    })
}

/// Dónde va cada sección: (categoría de antes, clave del título, pestaña, de lo básico).
const UBICACION: &[(&str, &str, &str, bool)] = &[
    ("Stream", "settings.stream.section_target", "stream", true),
    ("Stream", "settings.stream.section_local", "stream", true),
    // «Ajustado a esta PC», debajo de lo básico (como en la maqueta).
    ("Stream", "settings.stream.section_pc", "stream", true),
    // Extra: «Jugar fuera de casa» (la prueba de la red), también de lo básico.
    ("PSN & Network", "red.seccion", "stream", true),
    (
        "General",
        "settings.general.section_diagnostics",
        "apariencia",
        false,
    ),
    (
        "PSN & Network",
        "settings.psn.section_holepunch",
        "stream",
        false,
    ),
    ("System", "settings.system.section_steam", "stream", false),
    // «Al abrir» (qué perfil): de lo básico.
    (
        "System",
        "settings.system.section_profiles",
        "cuentas",
        true,
    ),
    ("Video", "settings.video.section_window", "imagen", true),
    ("Video", "settings.video.section_virtualcam", "clips", false),
    ("Extras", "settings.extras.section_image", "imagen", true),
    // Extra: «Pantalla grande en VR» (en avanzadas: todavía sin probar con un visor).
    ("Video", "vr.seccion", "imagen", false),
    (
        "Controls",
        "settings.controls.section_controller",
        "control",
        true,
    ),
    (
        "Controls",
        "settings.controls.section_haptics",
        "control",
        true,
    ),
    // Extra: pantallas táctiles (interfaz táctil, panel táctil en el juego, mando en pantalla).
    ("Controls", "tactil.seccion", "control", true),
    // Extra: el mouse como stick.
    ("Controls", "raton.seccion", "control", true),
    (
        "Extras",
        "settings.extras.section_controller",
        "control",
        false,
    ),
    (
        "Audio & Latency",
        "settings.audio.section_devices",
        "audio",
        true,
    ),
    (
        "Audio & Latency",
        "settings.audio.section_audio",
        "audio",
        true,
    ),
    (
        "Extras",
        "settings.extras.section_viewer",
        "capturadora",
        true,
    ),
    ("Extras", "settings.extras.section_recording", "clips", true),
    ("Extras", "settings.extras.section_discord", "clips", false),
    // Extra: control local por HTTP (Stream Deck, scripts), con lo avanzado de Clips.
    ("Extras", "settings.extras.section_control", "clips", false),
    ("Extras", "settings.extras.section_xbox", "cuentas", false),
    (
        "Extras",
        "settings.extras.section_appearance",
        "apariencia",
        true,
    ),
    ("Extras", "settings.extras.section_home", "apariencia", true),
    // Extra: las actualizaciones, a la vista.
    ("System", "settings.system.section_updates", "apariencia", true),
];

/// La pestaña de una sección (por su categoría y su título ya traducido), si es de lo básico y
/// su orden entre las básicas (el de la tabla; lo propio de cada pestaña va antes, con 0).
pub(crate) fn ubicar(cat: &str, titulo: &str) -> (usize, bool, usize) {
    UBICACION
        .iter()
        .enumerate()
        .find(|(_, (c, clave, _, _))| *c == cat && chiaki_i18n::t(clave) == titulo)
        .map(|(n, (_, _, p, basica))| (indice(p), *basica, n + 1))
        .unwrap_or((de_categoria(cat), false, usize::MAX))
}

/// Las categorías de antes que ponen algo en la pestaña `i`.
pub(crate) fn categorias(i: usize, todas: &[&'static str]) -> Vec<&'static str> {
    todas
        .iter()
        .copied()
        .filter(|cat| {
            de_categoria(cat) == i
                || UBICACION
                    .iter()
                    .any(|(c, _, p, _)| c == cat && indice(p) == i)
        })
        .collect()
}

/// Lo que solo tiene la pestaña `i`, antes de sus secciones de siempre (todo de lo básico).
pub(crate) fn propias(i: usize, shell: &mut AppShell, cx: &mut Context<AppShell>) -> Vec<Section> {
    match PESTANAS.get(i).copied() {
        Some("stream") => vec![modos(shell, cx), super::mis_presets::seccion(shell, cx)],
        Some("capturadora") => vec![capturadoras(shell, cx)],
        Some("cuentas") => cuentas(shell, cx),
        Some("apariencia") => super::personalizar::sections(shell, cx),
        Some("extensiones") => super::extensiones::sections(shell, cx),
        _ => Vec::new(),
    }
}

// ---------------------------------------------------------------------------
// Stream: los modos
// ---------------------------------------------------------------------------

/// The Stream modes. Each one sets "at home" and "away from home" (over the internet, one step
/// lighter: the home network's upload is usually the limit); by hand, everything is still in the
/// advanced options. Competitive and Laptop on battery also turn off what adds lag or uses the
/// GPU, and Cinema turns on whatever super resolution the GPU has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modo {
    Calidad,
    Equilibrado,
    MenosRetraso,
    Competitivo,
    Cine,
    WifiDebil,
    AhorroDatos,
    Bateria,
}

/// One side (at home or away): the PS5 and the PS4, with the same fps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Lado {
    res5: ResolutionPreset,
    /// PS5 codec: HEVC (otherwise H.264).
    hevc: bool,
    /// PS5 bitrate in kbps (0 = automatic).
    tasa5: u64,
    res4: ResolutionPreset,
    tasa4: u64,
    fps: FpsPreset,
}

const fn lado(
    res5: ResolutionPreset,
    hevc: bool,
    tasa5: u64,
    res4: ResolutionPreset,
    tasa4: u64,
    fps: FpsPreset,
) -> Lado {
    Lado {
        res5,
        hevc,
        tasa5,
        res4,
        tasa4,
        fps,
    }
}

/// What a mode does besides the video.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Extras {
    /// Nothing: the rest stays as it is.
    Igual,
    /// No vertical sync, super resolution or smoothness (Competitive and Laptop on battery).
    SinProcesar,
    /// The super resolution the GPU has (RTX Video, AMD or Intel).
    Escalado,
}

impl Modo {
    pub const TODOS: [Modo; 8] = [
        Modo::Calidad,
        Modo::Equilibrado,
        Modo::MenosRetraso,
        Modo::Competitivo,
        Modo::Cine,
        Modo::WifiDebil,
        Modo::AhorroDatos,
        Modo::Bateria,
    ];

    pub(crate) fn nombre(self) -> &'static str {
        match self {
            Modo::Calidad => t!("ajustes.modo_calidad"),
            Modo::Equilibrado => t!("ajustes.modo_equilibrado"),
            Modo::MenosRetraso => t!("ajustes.modo_menos_retraso"),
            Modo::Competitivo => t!("ajustes.modo_competitivo"),
            Modo::Cine => t!("ajustes.modo_cine"),
            Modo::WifiDebil => t!("ajustes.modo_wifi_debil"),
            Modo::AhorroDatos => t!("ajustes.modo_ahorro_datos"),
            Modo::Bateria => t!("ajustes.modo_bateria"),
        }
    }

    pub(crate) fn resumen(self) -> &'static str {
        match self {
            Modo::Calidad => t!("ajustes.modo_calidad_desc"),
            Modo::Equilibrado => t!("ajustes.modo_equilibrado_desc"),
            Modo::MenosRetraso => t!("ajustes.modo_menos_retraso_desc"),
            Modo::Competitivo => t!("ajustes.modo_competitivo_desc"),
            Modo::Cine => t!("ajustes.modo_cine_desc"),
            Modo::WifiDebil => t!("ajustes.modo_wifi_debil_desc"),
            Modo::AhorroDatos => t!("ajustes.modo_ahorro_datos_desc"),
            Modo::Bateria => t!("ajustes.modo_bateria_desc"),
        }
    }

    /// (at home, away). Away: the automatic bitrate and one resolution below home (540p in
    /// HEVC, which looks better than H.264 at a low bitrate), except the modes that already fix
    /// the bitrate for a bad network. Competitive uses H.264 on both sides: it decodes faster.
    fn valores(self) -> (Lado, Lado) {
        use FpsPreset::{Fps30, Fps60};
        use ResolutionPreset::{P1080, P540, P720};
        match self {
            Modo::Calidad => (
                lado(P1080, true, 30_000, P720, 15_000, Fps60),
                lado(P1080, true, 0, P720, 0, Fps60),
            ),
            Modo::Equilibrado => (
                lado(P1080, true, 0, P720, 0, Fps60),
                lado(P720, true, 0, P720, 0, Fps60),
            ),
            Modo::MenosRetraso => (
                lado(P720, false, 0, P540, 0, Fps60),
                lado(P540, true, 0, P540, 0, Fps60),
            ),
            Modo::Competitivo => (
                lado(P720, false, 0, P540, 0, Fps60),
                lado(P540, false, 0, P540, 0, Fps60),
            ),
            Modo::Cine => (
                lado(P1080, true, 50_000, P720, 15_000, Fps60),
                lado(P1080, true, 0, P720, 0, Fps60),
            ),
            Modo::WifiDebil => (
                lado(P720, true, 6_000, P540, 4_000, Fps60),
                lado(P540, true, 3_000, P540, 3_000, Fps60),
            ),
            Modo::AhorroDatos => (
                lado(P540, true, 2_000, P540, 2_000, Fps30),
                lado(P540, true, 2_000, P540, 2_000, Fps30),
            ),
            Modo::Bateria => (
                lado(P720, true, 0, P540, 0, Fps30),
                lado(P540, true, 0, P540, 0, Fps30),
            ),
        }
    }

    fn extras(self) -> Extras {
        match self {
            Modo::Competitivo | Modo::Bateria => Extras::SinProcesar,
            Modo::Cine => Extras::Escalado,
            _ => Extras::Igual,
        }
    }

    /// What the card shows ("1080p · 60 fps · HEVC", and the bitrate if the mode fixes it).
    pub(crate) fn linea(self) -> String {
        let (casa, _) = self.valores();
        let res = match casa.res5 {
            ResolutionPreset::P1080 => "1080p",
            ResolutionPreset::P720 => "720p",
            ResolutionPreset::P540 => "540p",
            ResolutionPreset::P360 => "360p",
        };
        let fps = casa.fps as u32;
        let codec = if casa.hevc { "HEVC" } else { "H.264" };
        match casa.tasa5 {
            0 => format!("{res} · {fps} fps · {codec}"),
            kbps => format!("{res} · {fps} fps · {codec} · {} Mbps", kbps / 1000),
        }
    }
}

/// A mode's codec: with HDR on, the HEVC modes keep it.
fn codec_de(hevc: bool, antes: Codec) -> Codec {
    match (hevc, antes == Codec::H265Hdr) {
        (true, true) => Codec::H265Hdr,
        (true, false) => Codec::H265,
        (false, _) => Codec::H264,
    }
}

fn codec_coincide(hevc: bool, codec: Codec) -> bool {
    match codec {
        Codec::H265 | Codec::H265Hdr => hevc,
        Codec::H264 => !hevc,
    }
}

/// Writes the mode for home and away, PS5 and PS4, and its extras.
pub fn aplicar_modo(s: &mut Settings, m: Modo) {
    let (casa, fuera) = m.valores();
    s.set_resolution_local_ps5(casa.res5);
    s.set_fps_local_ps5(casa.fps);
    s.set_bitrate_local_ps5(casa.tasa5);
    s.set_codec_local_ps5(codec_de(casa.hevc, s.codec_local_ps5()));
    s.set_resolution_local_ps4(casa.res4);
    s.set_fps_local_ps4(casa.fps);
    s.set_bitrate_local_ps4(casa.tasa4);

    s.set_resolution_remote_ps5(fuera.res5);
    s.set_fps_remote_ps5(fuera.fps);
    s.set_bitrate_remote_ps5(fuera.tasa5);
    s.set_codec_remote_ps5(codec_de(fuera.hevc, s.codec_remote_ps5()));
    s.set_resolution_remote_ps4(fuera.res4);
    s.set_fps_remote_ps4(fuera.fps);
    s.set_bitrate_remote_ps4(fuera.tasa4);

    match m.extras() {
        Extras::Igual => {}
        Extras::SinProcesar => {
            s.set_vsync_enabled(false);
            s.set_nv_rtx_vsr_enabled(false);
            s.set_amd_vsr_enabled(false);
            s.set_intel_vsr_enabled(false);
            s.set_amd_frc_enabled(false);
        }
        Extras::Escalado => {
            let gpu = chiaki_nvidia::resumen::resumen();
            s.set_nv_rtx_vsr_enabled(gpu.rtx_vsr());
            s.set_intel_vsr_enabled(gpu.intel_vsr());
            s.set_amd_vsr_enabled(gpu.es_amd());
        }
    }
}

/// The mode that matches the settings now, at home, away and in its extras (`None` = something
/// changed by hand). Cinema's super resolution depends on the GPU, so it doesn't count.
pub fn modo_actual(s: &Settings) -> Option<Modo> {
    let coincide = |casa: Lado, fuera: Lado| {
        s.resolution_local_ps5() == casa.res5
            && s.fps_local_ps5() == casa.fps
            && s.bitrate_local_ps5() == casa.tasa5
            && codec_coincide(casa.hevc, s.codec_local_ps5())
            && s.resolution_local_ps4() == casa.res4
            && s.fps_local_ps4() == casa.fps
            && s.bitrate_local_ps4() == casa.tasa4
            && s.resolution_remote_ps5() == fuera.res5
            && s.fps_remote_ps5() == fuera.fps
            && s.bitrate_remote_ps5() == fuera.tasa5
            && codec_coincide(fuera.hevc, s.codec_remote_ps5())
            && s.resolution_remote_ps4() == fuera.res4
            && s.fps_remote_ps4() == fuera.fps
            && s.bitrate_remote_ps4() == fuera.tasa4
    };
    let sin_procesar = || {
        !s.vsync_enabled()
            && !s.nv_rtx_vsr_enabled()
            && !s.amd_vsr_enabled()
            && !s.intel_vsr_enabled()
            && !s.amd_frc_enabled()
    };
    Modo::TODOS.into_iter().find(|m| {
        let (casa, fuera) = m.valores();
        coincide(casa, fuera) && (m.extras() != Extras::SinProcesar || sin_procesar())
    })
}

fn modos(shell: &mut AppShell, cx: &mut Context<AppShell>) -> Section {
    let actual = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        modo_actual(&s)
    };
    let tarjetas = Modo::TODOS.into_iter().enumerate().map(|(i, m)| {
        let elegido = actual == Some(m);
        div()
            .id(("ajustes-modo", i))
            .tab_index(0)
            // Como en la maqueta: `flex: 1 1 240px`, 18×20 de relleno y esquinas de 16.
            .flex_grow()
            .flex_basis(px(240.0))
            .min_w(px(200.0))
            .flex()
            .flex_col()
            .gap(px(theme::SP_2))
            .px(px(20.0))
            .py(px(18.0))
            .rounded(px(theme::RADIUS_LG))
            .cursor_pointer()
            .bg(if elegido {
                theme::surface2()
            } else {
                theme::surface()
            })
            .border_2()
            .border_color(if elegido {
                theme::accent()
            } else {
                theme::hairline()
            })
            .hover(|s| s.border_color(theme::accent_soft()))
            .focus(|s| s.border_color(theme::accent()))
            .on_click(cx.listener(move |shell, _, _, cx| {
                let r = shell
                    .backend
                    .settings()
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .update(|s| aplicar_modo(s, m));
                if let Err(e) = r {
                    tracing::warn!("settings: could not save the stream mode: {e}");
                }
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(17.0))
                            .font_weight(FontWeight(700.0))
                            .text_color(theme::text_primary())
                            .child(m.nombre()),
                    )
                    // «Para tu PC», en turquesa con texto oscuro (la maqueta).
                    .when(m == Modo::Equilibrado, |el| {
                        el.child(
                            div()
                                .px(px(10.0))
                                .py(px(3.0))
                                .rounded_full()
                                .bg(theme::info())
                                .text_size(px(theme::SIZE_CAPTION))
                                .font_weight(FontWeight(700.0))
                                .text_color(theme::bg())
                                .child(t!("ajustes.recomendado")),
                        )
                    }),
            )
            .child(
                div()
                    .text_color(theme::text_secondary())
                    .child(m.resumen()),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight(600.0))
                    .text_color(theme::accent_soft())
                    .child(m.linea()),
            )
            .into_any_element()
    });
    let tarjetas: Vec<AnyElement> = tarjetas.collect();
    let mut sec = Section::new(t!("ajustes.modo"));
    sec.suelta();
    sec.push(custom_row(
        t!("ajustes.modo"),
        Some(t!("ajustes.modo_desc")),
        "modo calidad equilibrado retraso latencia quality balanced latency preset mode",
        true,
        div()
            .flex()
            .flex_col()
            .gap(px(theme::SP_3))
            .child(
                div()
                    .text_size(px(theme::SIZE_CAPTION))
                    .text_color(theme::text_secondary())
                    .child(if actual.is_some() {
                        t!("ajustes.modo_desc")
                    } else {
                        t!("ajustes.modo_a_mano")
                    }),
            )
            .child(div().flex().flex_wrap().gap(px(14.0)).children(tarjetas))
            .into_any_element(),
    ));
    sec
}

// ---------------------------------------------------------------------------
// Capturadora
// ---------------------------------------------------------------------------

fn capturadoras(shell: &mut AppShell, cx: &mut Context<AppShell>) -> Section {
    let todas = crate::capturadora::todas(cx);
    let (preferida, guardado) = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        (s.plus_captura_dispositivo(), s.plus_captura_consolas())
    };
    let usada = crate::capturadora::elegir(&todas, &preferida);
    let mut sec = Section::new(t!("ajustes.capturadoras"));
    if todas.is_empty() {
        sec.push(super::info_row(
            t!("agregar.ninguna_captura"),
            "capturadora capture card hdmi usb",
        ));
    }
    for (i, nombre) in todas.iter().enumerate() {
        let en_uso = usada.as_deref() == Some(nombre.as_str());
        let nombre_boton = nombre.clone();
        let control: AnyElement = if en_uso {
            div()
                .flex()
                .items_center()
                .gap_1()
                .text_size(px(theme::SIZE_CAPTION))
                .text_color(theme::success())
                .child(icons::icon(icons::paths::CHECK, 14.0, theme::success()))
                .child(t!("ajustes.en_uso"))
                .into_any_element()
        } else {
            Button::new(("ajustes-capturadora", i), t!("agregar.usar_esta"))
                .variant(ButtonVariant::Ghost)
                .on_click(cx.listener(move |shell, _, _, cx| {
                    crate::capturadora::preferir(shell.backend.settings(), &nombre_boton, cx);
                }))
                .into_any_element()
        };
        sec.push(custom_row(
            nombre,
            None,
            "capturadora capture card hdmi usb dispositivo device",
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
                        .child(icons::icon(
                            icons::paths::CAPTURA,
                            16.0,
                            theme::text_secondary(),
                        ))
                        .child(
                            div()
                                .text_color(theme::text_primary())
                                .child(nombre.clone()),
                        ),
                )
                .child(control)
                .into_any_element(),
        ));
    }
    // Extra: qué consola llega por la capturadora en uso (lo que se elige en «Agregar» ›
    // Capturadora). Lo guardado antes de poder elegirla queda «Sin elegir» y se cambia aquí.
    if let Some(nombre) = usada {
        use chiaki_settings::captura::{con_fuente, fuente_de, Fuente};
        let mut opciones = vec![crate::components::SelectOption::new(
            "",
            t!("captura_consola.sin_elegir"),
        )];
        for f in [
            Fuente::Ps5,
            Fuente::Ps4,
            Fuente::Ps3,
            Fuente::Xbox,
            Fuente::Switch,
            Fuente::Otra,
        ] {
            opciones.push(crate::components::SelectOption::new(
                f.id(),
                f.nombre().unwrap_or(t!("captura_consola.otra")),
            ));
        }
        sec.push(super::select_row(
            "ajustes-capturadora-consola",
            t!("captura_consola.ajuste"),
            Some(t!("captura_consola.ajuste_desc")),
            "capturadora capture card consola console ps5 ps4 ps3 xbox switch retro hdcp",
            true,
            opciones,
            fuente_de(&guardado, &nombre).id(),
            move |v, s| {
                let lista = con_fuente(&s.plus_captura_consolas(), &nombre, Fuente::de(v));
                s.set_plus_captura_consolas(lista);
            },
        ));
    }
    sec.push(super::action_row(
        "ajustes-abrir-visor",
        t!("ajustes.abrir_visor"),
        Some(t!("ajustes.abrir_visor_desc")),
        "capturadora capture card visor viewer abrir open",
        true,
        t!("ajustes.abrir"),
        false,
        crate::capturadora::abrir,
    ));
    sec
}

// ---------------------------------------------------------------------------
// Cuentas
// ---------------------------------------------------------------------------

/// El estado de una cuenta, como en la maqueta: una píldora de 28 px con el color suave de
/// fondo y un punto («Conectada», en turquesa) o gris («Sin cuenta»).
fn pastilla(s: &'static str, color: gpui::Hsla, punto: bool) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(theme::SP_2))
        .h(px(28.0))
        .px(px(theme::SP_3))
        .rounded_full()
        .bg(if punto {
            color.opacity(0.12)
        } else {
            theme::surface2()
        })
        .text_size(px(13.0))
        .font_weight(FontWeight(700.0))
        .text_color(color)
        .when(punto, |el| el.child(div().size(px(8.0)).rounded_full().bg(color)))
        .child(s)
}

/// «En pruebas»: la etiqueta amarilla con texto oscuro de la maqueta.
fn en_pruebas() -> gpui::Div {
    div()
        .px(px(8.0))
        .py(px(2.0))
        .rounded_full()
        .bg(theme::etiqueta())
        .text_size(px(11.0))
        .font_weight(FontWeight(700.0))
        .text_color(theme::etiqueta_texto())
        .child(t!("ajustes.en_pruebas").to_uppercase())
}

/// Extra (como la maqueta): la tarjeta de una cuenta (22 de relleno, esquinas de 18).
fn tarjeta_cuenta() -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(theme::SP_4))
        .p(px(22.0))
        .rounded(px(18.0))
        .bg(theme::surface())
        .border_1()
        .border_color(theme::hairline())
}

/// Extra (como la maqueta): la cuenta con la que se entró, en un recuadro: el círculo, el
/// nombre y el resumen a la izquierda y los botones a la derecha.
fn fila_cuenta(
    circulo: gpui::Div,
    nombre: String,
    resumen: String,
    botones: gpui::Div,
) -> gpui::Div {
    div()
        .debug_selector(|| "cuenta-fila".into())
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(theme::SP_3))
        .px(px(theme::SP_4))
        .py(px(14.0))
        .rounded(px(14.0))
        .bg(theme::surface2())
        .child(
            // El círculo y el nombre crecen y nunca bajan de 280 px: si no caben con los
            // botones, los botones bajan a otra línea (antes el nombre quedaba en 0 px y salía
            // letra por letra).
            div()
                .flex()
                .flex_grow()
                .flex_basis(px(280.0))
                .min_w(px(280.0))
                .items_center()
                .gap(px(theme::SP_3))
                .child(circulo)
                .child(
                    div()
                        .debug_selector(|| "cuenta-nombre".into())
                        .flex()
                        .flex_col()
                        .flex_1()
                        .gap(px(2.0))
                        .min_w_0()
                        .child(
                            div()
                                .font_weight(FontWeight(700.0))
                                .text_color(theme::text_primary())
                                .child(nombre),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(theme::text_secondary())
                                .child(resumen),
                        ),
                ),
        )
        .child(botones.debug_selector(|| "cuenta-botones".into()))
}

/// La cabecera de una tarjeta de cuenta: nombre, para qué sirve y si está conectada.
fn cabecera(
    titulo: &'static str,
    desc: &'static str,
    conectada: bool,
    pruebas: bool,
) -> gpui::Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(theme::SP_3))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(17.0))
                                .font_weight(FontWeight(700.0))
                                .text_color(theme::text_primary())
                                .child(titulo),
                        )
                        .when(pruebas, |el| el.child(en_pruebas())),
                )
                .child(div().text_color(theme::text_secondary()).child(desc)),
        )
        .child(if conectada {
            pastilla(t!("ajustes.conectada"), theme::info(), true)
        } else {
            pastilla(t!("ajustes.sin_cuenta"), theme::text_secondary(), false)
        })
}

/// Las iniciales para el círculo de la cuenta («TU»).
fn iniciales(nombre: &str) -> String {
    nombre
        .chars()
        .filter(|c| c.is_alphanumeric())
        .take(2)
        .collect::<String>()
        .to_uppercase()
}

fn circulo(texto: String) -> gpui::Div {
    div()
        .flex_none()
        .size(px(40.0))
        .rounded_full()
        .bg(theme::surface2())
        .flex()
        .items_center()
        .justify_center()
        .font_weight(FontWeight(theme::WEIGHT_HEADLINE))
        .text_color(theme::accent_soft())
        .child(texto)
}

fn cuentas(shell: &mut AppShell, cx: &mut Context<AppShell>) -> Vec<Section> {
    let (conectada_ps, id_ps, streamer, vinculadas) = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let conectada = !s.psn_refresh_token().is_empty() && !s.psn_account_id().is_empty();
        let vinculadas: Vec<(String, bool, chiaki_settings::hosts::HostMac)> = s
            .registered_hosts()
            .into_iter()
            .map(|h| (h.server_nickname.clone(), h.target.is_ps5(), h.server_mac))
            .collect();
        (conectada, s.psn_account_id(), s.streamer_mode(), vinculadas)
    };
    let (detalles, mostrar_id) = cx
        .try_global::<SettingsUiState>()
        .map(|e| (e.detalles_psn, e.mostrar_id_psn))
        .unwrap_or_default();
    let invitado = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        crate::perfiles::es_invitado(&s)
    };

    // PlayStation Network.
    let nombres_ps: Vec<&str> = vinculadas.iter().map(|(n, _, _)| n.as_str()).collect();
    let resumen_ps = if nombres_ps.is_empty() {
        t!("ajustes.sin_consolas").to_owned()
    } else if streamer {
        // En modo streamer, sin los nombres de las consolas.
        t!("ajustes.consolas_n", n = nombres_ps.len())
    } else {
        t!(
            "ajustes.consolas_vinculadas",
            nombres = nombres_ps.join(", ")
        )
    };
    let mut ps = tarjeta_cuenta().child(cabecera(
        "PlayStation Network",
        t!("ajustes.psn_para"),
        conectada_ps,
        false,
    ));
    if conectada_ps {
        let etiqueta = t!("ajustes.cuenta_ps");
        ps = ps.child(fila_cuenta(
            circulo("PS".to_owned()),
            etiqueta.to_owned(),
            resumen_ps.clone(),
            div()
                .flex()
                .flex_wrap()
                .gap(px(theme::SP_2))
                .child(
                    Button::new("cuentas-ps-cambiar", t!("ajustes.cambiar_cuenta"))
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(|shell, _, _, _| entrar_ps(shell))),
                )
                .child(
                    Button::new("cuentas-ps-salir", t!("settings.psn.sign_out"))
                        .variant(ButtonVariant::Ghost)
                        .on_click(
                            cx.listener(|shell, _, _, cx| super::psn::cerrar_sesion(shell, cx)),
                        ),
                ),
        ));
        // «Detalles avanzados»: el ID de cuenta (oculto hasta pedirlo; nunca en modo streamer).
        let flecha = if detalles {
            icons::paths::CHEVRON_DOWN
        } else {
            icons::paths::CHEVRON_RIGHT
        };
        ps = ps.child(
            div()
                .id("cuentas-ps-detalles")
                .tab_index(0)
                .flex()
                .items_center()
                .gap_1()
                .cursor_pointer()
                .rounded(px(theme::RADIUS_SM))
                .border_2()
                .border_color(gpui::transparent_black())
                .focus(|s| s.border_color(theme::accent()))
                .text_size(px(theme::SIZE_CAPTION))
                .text_color(theme::text_secondary())
                .on_click(|_, _, cx| mutate_state(cx, |s| s.detalles_psn = !s.detalles_psn))
                .child(icons::icon(flecha, 14.0, theme::text_secondary()))
                .child(t!("ajustes.detalles_avanzados")),
        );
        if detalles {
            let id_visible: SharedString = if streamer {
                t!("settings.psn.account_hidden").into()
            } else if mostrar_id {
                id_ps.clone().into()
            } else {
                "••••••••••••".into()
            };
            ps = ps.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(theme::SP_3))
                    .p(px(theme::SP_3))
                    .rounded(px(theme::RADIUS_MD))
                    .bg(theme::surface2())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(theme::SIZE_CAPTION))
                                    .text_color(theme::text_secondary())
                                    .child(t!("regist.account_id")),
                            )
                            .child(div().text_color(theme::text_primary()).child(id_visible)),
                    )
                    .when(!streamer, |el| {
                        el.child(
                            Button::new(
                                "cuentas-ps-mostrar-id",
                                if mostrar_id {
                                    t!("ajustes.ocultar")
                                } else {
                                    t!("ajustes.mostrar")
                                },
                            )
                            .variant(ButtonVariant::Ghost)
                            .on_click(|_, _, cx| {
                                mutate_state(cx, |s| s.mostrar_id_psn = !s.mostrar_id_psn)
                            }),
                        )
                    }),
            );
        }
    } else {
        ps = ps
            .child(
                Button::new("cuentas-ps-entrar", t!("ajustes.entrar_ps"))
                    .variant(ButtonVariant::Primary)
                    .disabled(invitado)
                    .on_click(cx.listener(|shell, _, _, _| entrar_ps(shell))),
            )
            .child(
                div()
                    .text_size(px(theme::SIZE_CAPTION))
                    .text_color(theme::text_secondary())
                    .child(if invitado {
                        t!("ajustes.invitado_sin_cuentas")
                    } else {
                        t!("ajustes.sin_cuenta_ps_desc")
                    }),
            );
    }
    ps = ps.child(
        div()
            .id("cuentas-otro-perfil")
            .tab_index(0)
            .cursor_pointer()
            .rounded(px(theme::RADIUS_SM))
            .border_2()
            .border_color(gpui::transparent_black())
            .focus(|s| s.border_color(theme::accent()))
            .text_size(px(theme::SIZE_CAPTION))
            .text_color(theme::accent_soft())
            .on_click(
                cx.listener(|shell, _, _, cx| crate::pages::quien_juega::nuevo_perfil(shell, cx)),
            )
            .child(t!("ajustes.alguien_mas")),
    );
    let mut sec_ps = Section::new(t!("ajustes.cuentas"));
    // Cada cuenta ya es una tarjeta (como en la maqueta).
    sec_ps.suelta();
    sec_ps.push(custom_row(
        "PlayStation Network",
        Some(t!("ajustes.psn_para")),
        "psn playstation cuenta account sesion sesión login",
        true,
        ps.into_any_element(),
    ));

    // Microsoft (Xbox). La cuenta es la misma para todos los perfiles.
    let xbox = crate::pages::settings::xbox::conectado();
    let mut ms = tarjeta_cuenta().child(cabecera(
        "Microsoft (Xbox)",
        t!("ajustes.xbox_para"),
        xbox,
        false,
    ));
    if xbox {
        let gamertag = if streamer {
            t!("settings.extras.xbox_signed_in_anon").to_owned()
        } else {
            crate::pages::settings::xbox::gamertag()
                .unwrap_or_else(|| t!("settings.extras.xbox_signed_in_anon").to_owned())
        };
        let consolas = crate::pages::inicio_xbox::consolas(cx);
        let resumen = if consolas.is_empty() {
            t!("settings.extras.xbox_no_consoles").to_owned()
        } else if streamer {
            t!("ajustes.consolas_n", n = consolas.len())
        } else {
            t!(
                "ajustes.xbox_en_tu_cuenta",
                nombres = consolas
                    .iter()
                    .map(|c| c.nombre.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        let inicial = if streamer {
            "XB".to_owned()
        } else {
            iniciales(&gamertag)
        };
        ms = ms.child(fila_cuenta(
            circulo(inicial),
            gamertag,
            resumen,
            div()
                .flex()
                .flex_wrap()
                .gap(px(theme::SP_2))
                .child(
                    Button::new("cuentas-xbox-actualizar", t!("ajustes.actualizar_consolas"))
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(|shell, _, _, cx| {
                            crate::pages::settings::xbox::ver_consolas(shell, cx)
                        })),
                )
                .child(
                    Button::new("cuentas-xbox-salir", t!("settings.psn.sign_out"))
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(|shell, _, _, cx| {
                            crate::pages::settings::xbox::cerrar_sesion(shell, cx)
                        })),
                ),
        ));
    } else {
        ms = ms
            .child(
                Button::new("cuentas-xbox-entrar", t!("ajustes.entrar_xbox"))
                    .variant(ButtonVariant::Primary)
                    .disabled(invitado)
                    .on_click(cx.listener(|shell, _, _, cx| {
                        crate::pages::settings::xbox::iniciar_sesion(shell, cx)
                    })),
            )
            .child(
                div()
                    .text_size(px(theme::SIZE_CAPTION))
                    .text_color(theme::text_secondary())
                    .child(t!("ajustes.xbox_como")),
            );
    }
    ms = ms.child(
        div()
            .text_size(px(theme::SIZE_CAPTION))
            .text_color(theme::text_secondary())
            .child(t!("ajustes.xbox_compartida")),
    );
    sec_ps.push(custom_row(
        "Microsoft Xbox",
        Some(t!("ajustes.xbox_para")),
        "microsoft xbox cuenta account gamertag sesion sesión login",
        true,
        ms.into_any_element(),
    ));

    // Consolas vinculadas.
    let mut sec_vinculadas = Section::new(t!("ajustes.vinculadas"));
    for (i, (nombre, ps5, mac)) in vinculadas.into_iter().enumerate() {
        let modelo = if ps5 { "PS5" } else { "PS4" };
        let nombre_dialogo = nombre.clone();
        sec_vinculadas.push(custom_row(
            &nombre,
            Some(modelo),
            "consola console vinculada registered desvincular unlink",
            true,
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(theme::SP_4))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_color(theme::text_primary())
                                .child(nombre.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(theme::SIZE_CAPTION))
                                .text_color(theme::text_secondary())
                                .child(modelo),
                        ),
                )
                .child(
                    Button::new(("cuentas-desvincular", i), t!("ajustes.desvincular"))
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(move |shell, _, _, cx| {
                            confirmar_desvincular(shell, nombre_dialogo.clone(), mac, cx)
                        })),
                )
                .into_any_element(),
        ));
    }
    sec_vinculadas.push(custom_row(
        t!("ajustes.falta_alguna"),
        None,
        "agregar consola add console vincular",
        true,
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(theme::SP_4))
            .child(
                div()
                    .text_color(theme::text_secondary())
                    .child(t!("ajustes.falta_alguna")),
            )
            .child(
                Button::new("cuentas-agregar", t!("agregar.titulo"))
                    .variant(ButtonVariant::Primary)
                    .on_click(
                        cx.listener(|shell, _, _, cx| crate::pages::regist_wizard::open(shell, cx)),
                    ),
            )
            .into_any_element(),
    ));
    sec_vinculadas.push(super::info_row(
        t!("ajustes.cuentas_en_esta_pc"),
        "cuenta account guardar save pc",
    ));
    vec![sec_ps, sec_vinculadas]
}

fn entrar_ps(shell: &mut AppShell) {
    crate::psn_login::start_psn_login_for_settings(
        shell.backend.settings().clone(),
        shell.backend.event_sender(),
    );
}

fn confirmar_desvincular(
    shell: &mut AppShell,
    nombre: String,
    mac: chiaki_settings::hosts::HostMac,
    cx: &mut Context<AppShell>,
) {
    let weak = cx.entity().downgrade();
    let dialogo = Dialog::new(
        "cuentas-desvincular",
        t!("ajustes.desvincular_titulo", nombre = nombre),
        t!("ajustes.desvincular_desc"),
    )
    .button(DialogButton::new(t!("common.cancel"), ButtonVariant::Ghost))
    .button(
        DialogButton::new(t!("ajustes.desvincular"), ButtonVariant::Danger).action(move |_, cx| {
            let _ = weak.update(cx, |shell, cx| {
                let r = shell
                    .backend
                    .settings()
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .update(|s| s.remove_registered_host(mac));
                match r {
                    Ok(()) => {
                        tracing::info!("settings: console unlinked");
                        shell.push_toast(
                            ToastData::new(ToastKind::Success, t!("ajustes.desvinculada")),
                            cx,
                        );
                    }
                    Err(e) => tracing::warn!("settings: could not unlink the console: {e}"),
                }
                cx.notify();
            });
        }),
    );
    shell.push_dialog(dialogo, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_categoria_tiene_su_pestana() {
        for cat in super::super::CATEGORIES {
            assert!(de_categoria(cat) < PESTANAS.len());
        }
        // Lo de la tabla apunta a pestañas que existen y a categorías de antes.
        for (cat, _, p, _) in UBICACION {
            assert!(PESTANAS.contains(p), "{p}");
            assert!(super::super::CATEGORIES.contains(cat), "{cat}");
        }
    }

    #[test]
    fn cada_pestana_recibe_algo() {
        for (i, id) in PESTANAS.iter().enumerate() {
            let cats = categorias(i, &super::super::CATEGORIES);
            // Capturadora solo tiene el visor (de Extras) y sus propias tarjetas; Extensiones,
            // solo lo suyo.
            assert_eq!(cats.is_empty(), *id == "extensiones", "{id}");
            // En Windows y en Linux se ven todas (en otros, todas menos la capturadora).
            assert_eq!(
                visible(i),
                cfg!(any(windows, target_os = "linux")) || *id != "capturadora",
                "{id}"
            );
        }
    }

    #[test]
    fn los_modos_se_reconocen() {
        let base = std::env::temp_dir().join(format!("axolot-modos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let mut s = Settings::open_at(chiaki_settings::settings::SettingsPaths {
            base: base.clone(),
            settings: base.join("settings.ini"),
            default_settings: base.join("settings.ini"),
            placebo: base.join("placebo_render_params.ini"),
        })
        .unwrap();
        for m in Modo::TODOS {
            aplicar_modo(&mut s, m);
            assert_eq!(modo_actual(&s), Some(m));
        }
        // After Laptop on battery (already at 30 fps), a 60 fps mode for the change by hand.
        aplicar_modo(&mut s, Modo::Equilibrado);
        s.set_fps_local_ps5(FpsPreset::Fps30);
        assert_eq!(modo_actual(&s), None);
        // Fuera de casa también: un paso más liviano, y cambiarlo a mano ya no es el modo.
        aplicar_modo(&mut s, Modo::Equilibrado);
        assert_eq!(s.resolution_remote_ps5(), ResolutionPreset::P720);
        assert_eq!(s.fps_remote_ps5(), FpsPreset::Fps60);
        aplicar_modo(&mut s, Modo::MenosRetraso);
        assert_eq!(s.resolution_remote_ps5(), ResolutionPreset::P540);
        s.set_resolution_remote_ps4(ResolutionPreset::P1080);
        assert_eq!(modo_actual(&s), None);
        // Competitive turns off what adds lag; with vertical sync back on, it isn't anymore.
        s.set_vsync_enabled(true);
        aplicar_modo(&mut s, Modo::Competitivo);
        assert!(!s.vsync_enabled() && !s.amd_frc_enabled());
        assert_eq!(s.codec_remote_ps5(), Codec::H264);
        assert_eq!(modo_actual(&s), Some(Modo::Competitivo));
        s.set_vsync_enabled(true);
        assert_eq!(modo_actual(&s), None);
        // Data saver: 30 fps and 2 Mbps on both sides.
        aplicar_modo(&mut s, Modo::AhorroDatos);
        assert_eq!(s.fps_remote_ps4(), FpsPreset::Fps30);
        assert_eq!(s.bitrate_remote_ps5(), 2_000);
        assert_eq!(Modo::AhorroDatos.linea(), "540p · 30 fps · HEVC · 2 Mbps");
        assert_eq!(Modo::Equilibrado.linea(), "1080p · 60 fps · HEVC");
        let _ = std::fs::remove_dir_all(&base);
    }
}
