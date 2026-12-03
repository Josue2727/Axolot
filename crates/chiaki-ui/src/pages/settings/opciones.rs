//! Extra: las opciones nuevas de Ajustes → Extras, todas con su interruptor:
//!
//! - Inicio: al abrir Axolot, despertar la consola, última sesión y acceso a Clips.
//! - Imagen: brillo, contraste, gamma, saturación, temperatura, LUT .cube y FXAA (Remote Play y
//!   visor de capturadora).
//! - Visor de capturadora: siempre encima, escalado entero, HDR y fluidez con IA (Windows) y
//!   formato de F12.
//! - Controles: batería y vibración de los mandos que no son DualSense.
//! - Grabación: sonido, carpeta, nombre y antigüedad de los clips.

use chiaki_i18n::t;
use chiaki_plus::clips::Sonido;
use chiaki_settings::settings::Settings;
use gpui::{AsyncApp, ClipboardItem, Context, FocusHandle, PathPromptOptions, WeakEntity};

use super::{
    action_row, info_row, select_row, slider_row, text_row, toggle_row_with, Section,
};
use crate::app::AppShell;
use crate::components::{SelectOption, ToastData, ToastKind};

/// Suena el aviso de clip (al elegirlo o probarlo). En las pruebas, no: recorren todos los
/// selectores y sonaba en los parlantes de quien las corría.
fn sonar(s: Sonido) {
    if !cfg!(test) {
        s.sonar();
    }
}

/// Lo que hace falta de los ajustes para dibujar las filas.
struct Valores {
    al_abrir: String,
    despertar: bool,
    brillo: f64,
    contraste: f64,
    gamma: f64,
    saturacion: f64,
    temperatura: f64,
    lut: String,
    lut_fuerza: f64,
    fxaa: bool,
    encima: bool,
    entero: bool,
    vsync: bool,
    #[cfg_attr(not(windows), allow(dead_code))]
    captura_hdr: String,
    fsr_fg: bool,
    #[cfg_attr(not(windows), allow(dead_code))]
    escalado: String,
    #[cfg_attr(not(windows), allow(dead_code))]
    retro: String,
    #[cfg_attr(not(windows), allow(dead_code))]
    retro_lineas: String,
    #[cfg_attr(not(windows), allow(dead_code))]
    forma: String,
    #[cfg_attr(not(windows), allow(dead_code))]
    desentrelazar: bool,
    #[cfg_attr(not(windows), allow(dead_code))]
    retro_slang: String,
    #[cfg_attr(not(windows), allow(dead_code))]
    hud: bool,
    #[cfg_attr(not(windows), allow(dead_code))]
    cadencia: String,
    formato: String,
    bateria: bool,
    vibracion: bool,
    fuerza: i64,
    clip_sonido: bool,
    clip_sonido_tipo: String,
    clip_sonido_nombre: String,
    carpeta: String,
    clip_nombre: bool,
    clip_plantilla: String,
    retencion: i64,
    control: bool,
    control_puerto: i64,
}

fn valores(shell: &AppShell) -> Valores {
    let s = shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    Valores {
        al_abrir: s.plus_al_abrir(),
        despertar: s.plus_despertar_al_abrir(),
        brillo: s.plus_brillo().clamp(-0.5, 0.5),
        contraste: s.plus_contraste().clamp(0.5, 1.5),
        gamma: s.plus_gamma().clamp(0.5, 2.0),
        saturacion: s.plus_saturacion().clamp(0.0, 2.0),
        temperatura: s.plus_temperatura().clamp(-1.0, 1.0),
        lut: s.plus_lut(),
        lut_fuerza: s.plus_lut_fuerza().clamp(0.0, 1.0),
        fxaa: s.plus_fxaa(),
        encima: s.plus_visor_encima(),
        entero: s.plus_visor_entero(),
        vsync: s.plus_visor_vsync(),
        captura_hdr: s.plus_captura_hdr(),
        fsr_fg: s.plus_visor_fsr_fg(),
        escalado: s.plus_visor_escalado(),
        retro: s.plus_visor_retro(),
        retro_lineas: s.plus_visor_retro_lineas(),
        forma: s.plus_visor_forma(),
        desentrelazar: s.plus_visor_desentrelazar(),
        retro_slang: s.plus_visor_retro_slang(),
        hud: s.plus_visor_fluidez_hud(),
        cadencia: s.plus_visor_fluidez_cadencia(),
        formato: s.plus_captura_formato(),
        bateria: s.plus_bateria(),
        vibracion: s.plus_vibracion_otros(),
        fuerza: s.plus_vibracion_fuerza().clamp(0, 200),
        clip_sonido: s.plus_clip_sonido(),
        clip_sonido_tipo: s.plus_clip_sonido_tipo(),
        clip_sonido_nombre: s.plus_clip_sonido_nombre(),
        carpeta: s.plus_clips_carpeta(),
        clip_nombre: s.plus_clip_nombre(),
        clip_plantilla: s.plus_clip_plantilla(),
        retencion: s.plus_clips_retencion().clamp(0, 365),
        control: s.plus_control(),
        control_puerto: s.plus_control_puerto(),
    }
}

/// Redondea al paso del deslizador (evita 0.30000000000000004 en el INI).
fn paso(v: f64, paso: f64) -> f64 {
    (v / paso).round() * paso
}

/// «Como llega» en el valor neutro, si no el número con dos decimales.
fn texto_ajuste(v: f64, neutro: f64) -> String {
    if (v - neutro).abs() < 0.001 {
        t!("settings.extras.image_as_is").to_owned()
    } else {
        format!("{v:.2}")
    }
}

/// Sección «Inicio».
pub(super) fn inicio(shell: &AppShell) -> Section {
    let v = valores(shell);
    let mut sec = Section::new(t!("settings.extras.section_home"));
    sec.push(select_row(
        "plus-al-abrir",
        t!("settings.extras.open_on_start"),
        Some(t!("settings.extras.open_on_start_desc")),
        "inicio abrir arrancar al abrir start open launch capturadora capture ultima última last consola console conectar connect",
        true,
        vec![
            SelectOption::new("inicio", t!("settings.extras.open_home")),
            SelectOption::new("capturadora", t!("settings.extras.open_capture")),
            SelectOption::new("ultima", t!("settings.extras.open_last")),
        ],
        match v.al_abrir.as_str() {
            "capturadora" | "ultima" => v.al_abrir.clone(),
            _ => "inicio".to_owned(),
        },
        |valor, s| s.set_plus_al_abrir(valor.to_owned()),
    ));
    sec.push(toggle_row_with(
        "plus-despertar-al-abrir",
        t!("settings.extras.wake_on_start"),
        Some(t!("settings.extras.wake_on_start_desc")),
        "despertar encender reposo wake rest mode standby al abrir start consola console ps5",
        true,
        v.despertar,
        |on, s| s.set_plus_despertar_al_abrir(on),
    ));
    sec
}

/// Brillo, contraste y gamma, al final de la sección «Imagen».
pub(super) fn imagen(shell: &AppShell, sec: &mut Section) {
    let v = valores(shell);
    let etiquetas =
        "imagen image brillo brightness contraste contrast gamma color video capturadora capture";
    sec.push(slider_row(
        "plus-brillo",
        t!("settings.extras.brightness"),
        Some(t!("settings.extras.brightness_desc")),
        etiquetas,
        true,
        v.brillo,
        -0.5,
        0.5,
        0.05,
        texto_ajuste(v.brillo, 0.0),
        |x, s| {
            s.set_plus_brillo(paso(x, 0.05));
            crate::plus::aplicar_nitidez(s);
        },
    ));
    sec.push(slider_row(
        "plus-contraste",
        t!("settings.extras.contrast"),
        Some(t!("settings.extras.contrast_desc")),
        etiquetas,
        true,
        v.contraste,
        0.5,
        1.5,
        0.05,
        texto_ajuste(v.contraste, 1.0),
        |x, s| {
            s.set_plus_contraste(paso(x, 0.05));
            crate::plus::aplicar_nitidez(s);
        },
    ));
    sec.push(slider_row(
        "plus-gamma",
        t!("settings.extras.gamma"),
        Some(t!("settings.extras.gamma_desc")),
        etiquetas,
        true,
        v.gamma,
        0.5,
        2.0,
        0.05,
        texto_ajuste(v.gamma, 1.0),
        |x, s| {
            s.set_plus_gamma(paso(x, 0.05));
            crate::plus::aplicar_nitidez(s);
        },
    ));
    // Extra: color — saturación, temperatura, LUT .cube y FXAA.
    sec.push(slider_row(
        "plus-saturacion",
        t!("settings.extras.saturation"),
        Some(t!("settings.extras.saturation_desc")),
        etiquetas,
        true,
        v.saturacion,
        0.0,
        2.0,
        0.05,
        texto_ajuste(v.saturacion, 1.0),
        |x, s| {
            s.set_plus_saturacion(paso(x, 0.05));
            crate::plus::aplicar_nitidez(s);
        },
    ));
    sec.push(slider_row(
        "plus-temperatura",
        t!("settings.extras.temperature"),
        Some(t!("settings.extras.temperature_desc")),
        etiquetas,
        true,
        v.temperatura,
        -1.0,
        1.0,
        0.05,
        if v.temperatura.abs() < 0.001 {
            t!("settings.extras.image_as_is").to_owned()
        } else {
            format!("{:+.2}", v.temperatura)
        },
        |x, s| {
            s.set_plus_temperatura(paso(x, 0.05));
            crate::plus::aplicar_nitidez(s);
        },
    ));
    // La LUT, solo en Windows: en Linux el sombreador de gpui todavía no la aplica.
    if cfg!(windows) {
        let nombre = std::path::Path::new(&v.lut)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let hay_lut = !v.lut.is_empty();
        let detalle = if hay_lut {
            t!("settings.extras.lut_in_use", name = nombre)
        } else {
            t!("settings.extras.lut_desc").to_owned()
        };
        sec.push(action_row(
            "plus-lut",
            t!("settings.extras.lut"),
            Some(&detalle),
            "lut cube .cube color colour grading etalonaje look estilo filtro filter resolve",
            true,
            t!("common.select"),
            false,
            elegir_lut,
        ));
        sec.push(slider_row(
            "plus-lut-fuerza",
            t!("settings.extras.lut_strength"),
            None,
            "lut cube intensidad strength fuerza",
            hay_lut,
            v.lut_fuerza,
            0.0,
            1.0,
            0.05,
            format!("{:.0} %", v.lut_fuerza * 100.0),
            |x, s| {
                s.set_plus_lut_fuerza(paso(x, 0.05));
                crate::plus::aplicar_nitidez(s);
            },
        ));
        sec.push(action_row(
            "plus-lut-quitar",
            t!("settings.extras.lut_remove"),
            None,
            "lut cube quitar remove",
            hay_lut,
            t!("settings.consoles.remove"),
            false,
            |shell, cx| {
                guardar(shell, cx, |s| {
                    s.set_plus_lut(String::new());
                    crate::plus::aplicar_nitidez(s);
                });
            },
        ));
    }
    sec.push(toggle_row_with(
        "plus-fxaa",
        t!("settings.extras.fxaa"),
        Some(t!("settings.extras.fxaa_desc")),
        "fxaa antialiasing suavizar bordes smooth edges dientes de sierra jaggies",
        true,
        v.fxaa,
        |on, s| {
            s.set_plus_fxaa(on);
            crate::plus::aplicar_nitidez(s);
        },
    ));
    let tocado = v.brillo.abs() > 0.001
        || (v.contraste - 1.0).abs() > 0.001
        || (v.gamma - 1.0).abs() > 0.001
        || (v.saturacion - 1.0).abs() > 0.001
        || v.temperatura.abs() > 0.001
        || !v.lut.is_empty()
        || (v.lut_fuerza - 1.0).abs() > 0.001
        || v.fxaa;
    sec.push(action_row(
        "plus-imagen-restablecer",
        t!("settings.extras.image_reset"),
        Some(t!("settings.extras.image_reset_desc")),
        etiquetas,
        tocado,
        t!("settings.extras.image_reset_button"),
        false,
        |shell, cx| {
            guardar(shell, cx, |s| {
                s.set_plus_brillo(0.0);
                s.set_plus_contraste(1.0);
                s.set_plus_gamma(1.0);
                s.set_plus_saturacion(1.0);
                s.set_plus_temperatura(0.0);
                s.set_plus_lut(String::new());
                s.set_plus_lut_fuerza(1.0);
                s.set_plus_fxaa(false);
                crate::plus::aplicar_nitidez(s);
            });
        },
    ));
}

/// Sección «Visor de capturadora».
pub(super) fn visor(shell: &AppShell) -> Section {
    let v = valores(shell);
    let mut sec = Section::new(t!("settings.extras.section_viewer"));
    sec.push(toggle_row_with(
        "plus-visor-encima",
        t!("settings.extras.viewer_on_top"),
        Some(t!("settings.extras.viewer_on_top_desc")),
        "visor capturadora capture viewer ventana window encima on top siempre always topmost",
        true,
        v.encima,
        |on, s| s.set_plus_visor_encima(on),
    ));
    sec.push(toggle_row_with(
        "plus-visor-entero",
        t!("settings.extras.viewer_integer"),
        Some(t!("settings.extras.viewer_integer_desc")),
        "visor capturadora capture viewer escalado entero integer scaling pixel nitido nítido sharp",
        true,
        v.entero,
        |on, s| s.set_plus_visor_entero(on),
    ));
    // Extra: retro filters, game lines, picture shape and deinterlacing (the Linux viewer
    // doesn't have them yet).
    #[cfg(windows)]
    {
        use chiaki_captura::retro::{Filtro, Forma, Lineas};
        let filtro = Filtro::de_clave(&v.retro);
        sec.push(select_row(
            "plus-visor-retro",
            t!("retro.filtro"),
            Some(t!("retro.filtro_desc")),
            "visor capturadora capture viewer retro crt tv television televisión scanlines lineas líneas pvm monitor mascara máscara mask pixel nitido nítido sharp snes nes ps1 ps2 consola antigua old console",
            true,
            Filtro::TODOS
                .iter()
                .map(|f| SelectOption::new(f.clave(), f.nombre()))
                .collect(),
            filtro.clave(),
            |valor, s| s.set_plus_visor_retro(valor.to_owned()),
        ));
        // The user's RetroArch preset: the file, checked before it's kept.
        if filtro == Filtro::Slang {
            let detalle = if v.retro_slang.is_empty() {
                t!("retro.slang_archivo_desc").to_owned()
            } else {
                t!(
                    "settings.extras.lut_in_use",
                    name = chiaki_captura::slang::nombre(&v.retro_slang)
                )
            };
            sec.push(action_row(
                "plus-visor-slang",
                t!("retro.slang_archivo"),
                Some(&detalle),
                "visor capturadora capture viewer retro shader sombreador slang slangp retroarch librashader crt royale xbr scalefx",
                true,
                t!("common.select"),
                false,
                elegir_slang,
            ));
        }
        if filtro.con_lineas() {
            sec.push(select_row(
                "plus-visor-retro-lineas",
                t!("retro.lineas_juego"),
                Some(t!("retro.lineas_juego_desc")),
                "visor capturadora capture viewer retro crt scanlines lineas líneas lines 224 240 480 resolucion resolución resolution juego game",
                true,
                Lineas::TODOS
                    .iter()
                    .map(|l| SelectOption::new(l.clave(), l.nombre()))
                    .collect(),
                Lineas::de_clave(&v.retro_lineas).clave(),
                |valor, s| s.set_plus_visor_retro_lineas(valor.to_owned()),
            ));
        }
        sec.push(select_row(
            "plus-visor-forma",
            t!("retro.forma"),
            Some(t!("retro.forma_desc")),
            "visor capturadora capture viewer retro forma shape aspecto aspect ratio relacion relación 4:3 8:7 16:9 estirar stretch",
            true,
            Forma::TODOS
                .iter()
                .map(|f| SelectOption::new(f.clave(), f.nombre()))
                .collect(),
            Forma::de_clave(&v.forma).clave(),
            |valor, s| s.set_plus_visor_forma(valor.to_owned()),
        ));
        sec.push(toggle_row_with(
            "plus-visor-desentrelazar",
            t!("retro.desentrelazar"),
            Some(t!("retro.desentrelazar_desc")),
            "visor capturadora capture viewer retro desentrelazar deinterlace entrelazado interlaced 480i 576i peine comb lineas líneas ps2 wii",
            true,
            v.desentrelazar,
            |on, s| s.set_plus_visor_desentrelazar(on),
        ));
    }
    sec.push(toggle_row_with(
        "plus-visor-vsync",
        t!("settings.extras.viewer_vsync"),
        Some(t!("settings.extras.viewer_vsync_desc")),
        "visor capturadora capture viewer vsync sincronizacion sincronización vertical sync tearing corte línea linea freesync gsync latencia latency",
        true,
        v.vsync,
        |on, s| s.set_plus_visor_vsync(on),
    ));
    // Extra: HDR de la capturadora (el visor de Linux todavía no lo tiene).
    #[cfg(windows)]
    {
        use chiaki_captura::hdr::Pedido;
        sec.push(select_row(
            "plus-captura-hdr",
            t!("captura_hdr.titulo"),
            Some(t!("captura_hdr.desc")),
            "visor capturadora capture viewer hdr hdr10 pq hlg 10 bits p010 y210 bt.2020 tonos tone mapping",
            true,
            Pedido::TODOS
                .iter()
                .map(|p| SelectOption::new(p.clave(), p.nombre()))
                .collect(),
            Pedido::de_clave(&v.captura_hdr).clave(),
            |valor, s| s.set_plus_captura_hdr(valor.to_owned()),
        ));
    }
    // Extra: quién amplía con F7 en el visor: AMD FSR 4 o Intel XeSS (solo Windows).
    #[cfg(windows)]
    {
        use chiaki_captura::escalado::Motor;
        sec.push(select_row(
            "plus-visor-escalado",
            t!("settings.extras.viewer_upscaler"),
            Some(t!("settings.extras.viewer_upscaler_desc")),
            "visor capturadora capture viewer ampliar escalar upscale upscaling superresolucion superresolución super resolution fsr 4 amd xess intel arc f7",
            true,
            Motor::TODOS
                .iter()
                .map(|m| SelectOption::new(m.clave(), m.nombre()))
                .collect(),
            Motor::de_clave(&v.escalado).clave(),
            |valor, s| s.set_plus_visor_escalado(valor.to_owned()),
        ));
    }
    // Fluidez con IA: AMD FSR Frame Generation 4 (solo el visor de Windows la tiene).
    if cfg!(windows) {
        sec.push(toggle_row_with(
            "plus-visor-fsr-fg",
            t!("settings.extras.viewer_fsr_fg"),
            Some(t!("settings.extras.viewer_fsr_fg_desc")),
            "visor capturadora capture viewer fluidez smooth interpolacion interpolación interpolation generacion generación frame generation fsr fg amd ia ai radeon rx 9000 120 fps",
            true,
            v.fsr_fg,
            |on, s| s.set_plus_visor_fsr_fg(on),
        ));
    }
    // Extra: el candado del HUD y el ritmo del juego (solo Windows). El multiplicador (×3, ×4)
    // no tiene fila: hoy ni AMD FRC ni FSR FG 4.0.2 dan más de una intermedia por cuadro.
    #[cfg(windows)]
    {
        use chiaki_captura::compas::Cadencia;
        sec.push(toggle_row_with(
            "plus-visor-fluidez-hud",
            t!("settings.extras.viewer_fluidez_hud"),
            Some(t!("settings.extras.viewer_fluidez_hud_desc")),
            "visor capturadora capture viewer fluidez smooth interpolacion interpolación interpolation hud marcador scoreboard minimapa minimap texto text quieto steady",
            true,
            v.hud,
            |on, s| s.set_plus_visor_fluidez_hud(on),
        ));
        sec.push(select_row(
            "plus-visor-fluidez-cadencia",
            t!("settings.extras.viewer_fluidez_cadencia"),
            Some(t!("settings.extras.viewer_fluidez_cadencia_desc")),
            "visor capturadora capture viewer fluidez smooth interpolacion interpolación interpolation ritmo cadencia cadence pace 30 fps 60 bloqueado locked",
            true,
            Cadencia::TODAS
                .iter()
                .map(|c| {
                    let nombre = match c {
                        Cadencia::Auto => t!("captura_hdr.auto"),
                        Cadencia::Treinta => t!("settings.extras.viewer_fluidez_cadencia_30"),
                    };
                    SelectOption::new(c.clave(), nombre)
                })
                .collect(),
            Cadencia::de_clave(&v.cadencia).clave(),
            |valor, s| s.set_plus_visor_fluidez_cadencia(valor.to_owned()),
        ));
    }
    sec.push(select_row(
        "plus-captura-formato",
        t!("settings.extras.screenshot_format"),
        Some(t!("settings.extras.screenshot_format_desc")),
        "captura screenshot f12 foto imagen png jpg jpeg formato format",
        true,
        vec![
            SelectOption::new("png", t!("settings.extras.format_png")),
            SelectOption::new("jpg", t!("settings.extras.format_jpg")),
        ],
        if v.formato.trim().eq_ignore_ascii_case("jpg") {
            "jpg"
        } else {
            "png"
        },
        |valor, s| s.set_plus_captura_formato(valor.to_owned()),
    ));
    sec
}

/// Batería y vibración, al final de la sección «Mando».
pub(super) fn mando(shell: &AppShell, sec: &mut Section) {
    let v = valores(shell);
    sec.push(toggle_row_with(
        "plus-bateria",
        t!("settings.extras.battery"),
        Some(t!("settings.extras.battery_desc")),
        "bateria batería battery carga charge mando control controller dualsense xbox 8bitdo",
        true,
        v.bateria,
        |on, s| s.set_plus_bateria(on),
    ));
    if v.bateria {
        let texto = match crate::bateria::lista() {
            Some(l) => t!("settings.extras.battery_list", list = l),
            None => t!("settings.extras.battery_none").to_owned(),
        };
        sec.push(info_row(
            &texto,
            "bateria batería battery mando control controller",
        ));
    }
    sec.push(toggle_row_with(
        "plus-vibracion-otros",
        t!("settings.extras.other_rumble"),
        Some(t!("settings.extras.other_rumble_desc")),
        "vibracion vibración rumble xbox 8bitdo mando control controller motor",
        true,
        v.vibracion,
        |on, s| {
            s.set_plus_vibracion_otros(on);
            crate::plus::aplicar_nitidez(s);
        },
    ));
    sec.push(slider_row(
        "plus-vibracion-fuerza",
        t!("settings.extras.other_rumble_strength"),
        Some(t!("settings.extras.other_rumble_strength_desc")),
        "vibracion vibración rumble fuerza strength intensidad intensity xbox 8bitdo",
        v.vibracion,
        v.fuerza as f64,
        10.0,
        200.0,
        10.0,
        t!("settings.extras.percent_value", n = v.fuerza),
        |x, s| {
            s.set_plus_vibracion_fuerza(paso(x, 10.0) as i64);
            crate::plus::aplicar_nitidez(s);
        },
    ));
}

/// Sonido, carpeta, nombre y antigüedad de los clips, al final de «Grabación».
pub(super) fn clips(shell: &AppShell, sec: &mut Section, foco_plantilla: FocusHandle) {
    let v = valores(shell);
    sec.push(toggle_row_with(
        "plus-clip-sonido",
        t!("settings.extras.clip_sound"),
        Some(t!("settings.extras.clip_sound_desc")),
        "clip sonido sound aviso alerta medal guardar save",
        true,
        v.clip_sonido,
        |on, s| s.set_plus_clip_sonido(on),
    ));
    let hay_propio = chiaki_plus::clips::hay_propio();
    let mut sonidos: Vec<SelectOption> = Sonido::TODOS
        .into_iter()
        .map(|s| SelectOption::new(s.id(), chiaki_i18n::t(s.clave_nombre())))
        .collect();
    if hay_propio {
        let nombre = v.clip_sonido_nombre.trim();
        let etiqueta = if nombre.is_empty() {
            t!("settings.extras.clip_sound_custom").to_owned()
        } else {
            t!("settings.extras.clip_sound_custom_named", name = nombre)
        };
        sonidos.push(SelectOption::new(Sonido::Propio.id(), etiqueta));
    }
    // Si el propio ya no está, suena (y se marca) Burbuja.
    let elegido = match Sonido::de(&v.clip_sonido_tipo) {
        Sonido::Propio if !hay_propio => Sonido::Burbuja,
        s => s,
    };
    sec.push(select_row(
        "plus-clip-sonido-tipo",
        t!("settings.extras.clip_sound_kind"),
        Some(t!("settings.extras.clip_sound_kind_desc")),
        "clip sonido sound destello burbuja cristal flash bubble crystal propio tuyo own custom",
        v.clip_sonido,
        sonidos,
        elegido.id(),
        |valor, s| {
            s.set_plus_clip_sonido_tipo(valor.to_owned());
            // Al elegirlo, que suene: así se compara sin buscar el botón.
            sonar(Sonido::de(valor));
        },
    ));
    sec.push(action_row(
        "plus-clip-sonido-probar",
        t!("settings.extras.clip_sound_test"),
        Some(t!("settings.extras.clip_sound_test_desc")),
        "clip sonido sound probar escuchar test play",
        v.clip_sonido,
        t!("settings.extras.clip_sound_test_button"),
        false,
        |shell, _cx| {
            let tipo = shell
                .backend
                .settings()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .plus_clip_sonido_tipo();
            sonar(Sonido::de(&tipo));
        },
    ));
    sec.push(action_row(
        "plus-clip-sonido-propio",
        t!("settings.extras.clip_sound_pick"),
        Some(if hay_ffmpeg() {
            t!("settings.extras.clip_sound_pick_desc")
        } else {
            t!("settings.extras.clip_sound_pick_desc_wav")
        }),
        "clip sonido sound propio tuyo own custom wav mp3 ogg archivo file elegir cambiar change medal",
        v.clip_sonido,
        t!("settings.extras.clip_sound_pick_button"),
        false,
        elegir_sonido,
    ));

    let propia = !v.carpeta.trim().is_empty();
    let subtitulo = if propia {
        v.carpeta.trim().to_owned()
    } else {
        match chiaki_plus::obs::carpeta_para_mostrar() {
            Some(c) => t!("settings.extras.clips_folder_obs", folder = c.display()),
            None => t!("settings.extras.clips_folder_obs_unknown").to_owned(),
        }
    };
    let etiquetas = "clips carpeta folder directorio directory guardar save obs grabaciones";
    sec.push(action_row(
        "plus-clips-carpeta",
        t!("settings.extras.clips_folder"),
        Some(&subtitulo),
        etiquetas,
        true,
        t!("settings.extras.clips_folder_button"),
        false,
        elegir_carpeta,
    ));
    sec.push(action_row(
        "plus-clips-carpeta-obs",
        t!("settings.extras.clips_folder_reset"),
        Some(t!("settings.extras.clips_folder_reset_desc")),
        etiquetas,
        propia,
        t!("settings.extras.clips_folder_reset_button"),
        false,
        |shell, cx| guardar(shell, cx, |s| s.set_plus_clips_carpeta(String::new())),
    ));
    sec.push(toggle_row_with(
        "plus-clip-nombre",
        t!("settings.extras.clip_name"),
        Some(t!("settings.extras.clip_name_desc")),
        "clip nombre name juego game fecha date renombrar rename",
        true,
        v.clip_nombre,
        |on, s| s.set_plus_clip_nombre(on),
    ));
    // The name format: the ready-made ones, shown as the name they give, or your own.
    use chiaki_plus::clips::{nombre_con_plantilla, Datos, PLANTILLAS, PLANTILLA_POR_DEFECTO};
    let muestra = |plantilla: &str| {
        let datos = Datos {
            juego: Some("Astro Bot"),
            consola: "PS5",
            fecha: (2026, 11, 27, 18, 30, 5),
            segundos: Some(30),
        };
        nombre_con_plantilla(plantilla, &datos, "")
    };
    let actual = match v.clip_plantilla.trim() {
        "" => PLANTILLA_POR_DEFECTO.to_owned(),
        p => p.to_owned(),
    };
    let mut formatos: Vec<SelectOption> = PLANTILLAS
        .iter()
        .map(|p| SelectOption::new(*p, muestra(p)))
        .collect();
    if !PLANTILLAS.contains(&actual.as_str()) {
        formatos.push(SelectOption::new(
            actual.clone(),
            t!("settings.extras.clip_format_custom"),
        ));
    }
    let etiquetas = "clip nombre name formato format plantilla template fecha date hora time \
                     consola console duracion duration renombrar rename";
    let ejemplo = t!(
        "settings.extras.clip_format_desc",
        example = format!("{}.mp4", muestra(&actual))
    );
    sec.push(select_row(
        "plus-clip-formato",
        t!("settings.extras.clip_format"),
        Some(&ejemplo),
        etiquetas,
        v.clip_nombre,
        formatos,
        actual,
        |valor, s| s.set_plus_clip_plantilla(valor.to_owned()),
    ));
    let variables = t!(
        "settings.extras.clip_template_desc",
        vars = chiaki_plus::clips::VARIABLES
    );
    sec.push(text_row(
        "plus-clip-plantilla",
        t!("settings.extras.clip_template"),
        Some(&variables),
        etiquetas,
        v.clip_nombre,
        v.clip_plantilla.clone(),
        PLANTILLA_POR_DEFECTO,
        foco_plantilla,
        |texto, s| s.set_plus_clip_plantilla(texto.chars().take(200).collect()),
    ));
    sec.push(slider_row(
        "plus-clips-retencion",
        t!("settings.extras.clips_retention"),
        Some(t!("settings.extras.clips_retention_desc")),
        "clips borrar viejos antiguos delete old papelera recycle bin dias días days espacio disco",
        true,
        v.retencion as f64,
        0.0,
        90.0,
        1.0,
        if v.retencion == 0 {
            t!("settings.extras.retention_never").to_owned()
        } else {
            t!("settings.extras.retention_days", n = v.retencion)
        },
        |x, s| s.set_plus_clips_retencion(x.round() as i64),
    ));
}

/// Extra: control local por HTTP (Stream Deck, Companion, scripts) con su puerto y token.
pub(super) fn control(shell: &AppShell, foco_puerto: FocusHandle) -> Section {
    let v = valores(shell);
    let etiquetas = "http api control local stream deck companion script token puerto port \
                     captura screenshot grabar record clip";
    let efectivo = chiaki_plus::control::Config::de(true, v.control_puerto, &"x".repeat(16))
        .map_or(chiaki_plus::control::PUERTO_POR_DEFECTO, |c| c.puerto);
    let mut sec = Section::new(t!("settings.extras.section_control"));
    sec.push(toggle_row_with(
        "plus-control",
        t!("settings.extras.control"),
        Some(t!("settings.extras.control_desc")),
        etiquetas,
        true,
        v.control,
        |on, s| {
            s.set_plus_control(on);
            if on && s.plus_control_token().trim().len() < 16 {
                s.set_plus_control_token(chiaki_plus::control::token_nuevo());
            }
            crate::plus::control_al_dia(s);
        },
    ));
    let direccion = t!(
        "settings.extras.control_address",
        url = format!("http://127.0.0.1:{efectivo}/v1/status")
    );
    sec.push(text_row(
        "plus-control-puerto",
        t!("settings.extras.control_port"),
        Some(&direccion),
        etiquetas,
        v.control,
        if v.control_puerto == 0 {
            String::new()
        } else {
            v.control_puerto.to_string()
        },
        "38470",
        foco_puerto,
        |texto, s| {
            let digitos: String = texto.chars().filter(char::is_ascii_digit).take(5).collect();
            s.set_plus_control_puerto(digitos.parse().unwrap_or(0));
            crate::plus::control_al_dia(s);
        },
    ));
    sec.push(action_row(
        "plus-control-copiar",
        t!("settings.extras.control_token"),
        Some(t!("settings.extras.control_token_desc")),
        etiquetas,
        v.control,
        t!("settings.extras.control_copy"),
        false,
        |shell, cx| {
            let token = shell
                .backend
                .settings()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .plus_control_token();
            cx.write_to_clipboard(ClipboardItem::new_string(token));
            shell.push_toast(
                ToastData::new(ToastKind::Success, t!("settings.extras.control_copied")),
                cx,
            );
        },
    ));
    sec.push(action_row(
        "plus-control-nuevo",
        t!("settings.extras.control_new"),
        Some(t!("settings.extras.control_new_desc")),
        etiquetas,
        v.control,
        t!("settings.extras.control_new_button"),
        false,
        |shell, cx| {
            guardar(shell, cx, |s| {
                s.set_plus_control_token(chiaki_plus::control::token_nuevo());
                crate::plus::control_al_dia(s);
            });
            tracing::info!("settings: new local control token");
            shell.push_toast(
                ToastData::new(ToastKind::Success, t!("settings.extras.control_new_done")),
                cx,
            );
        },
    ));
    sec
}

/// Guarda en los ajustes desde un botón y vuelve a dibujar.
fn guardar(shell: &mut AppShell, cx: &mut Context<AppShell>, f: impl FnOnce(&mut Settings)) {
    let r = shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .update(f);
    if let Err(e) = r {
        tracing::warn!("settings: could not save: {e}");
    }
    cx.notify();
}

/// ¿Hay ffmpeg para convertir MP3/OGG? (se mira una vez).
fn hay_ffmpeg() -> bool {
    static HAY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *HAY.get_or_init(|| chiaki_plus::vertical::ffmpeg().is_some())
}

/// Extra: elige una LUT .cube, la lee para ver que sirve y la deja puesta.
fn elegir_lut(_shell: &mut AppShell, cx: &mut Context<AppShell>) {
    let rx = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: None,
    });
    cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
        let Ok(Ok(Some(mut rutas))) = rx.await else {
            return;
        };
        let Some(ruta) = rutas.pop() else {
            return;
        };
        let nombre = ruta
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        // Una LUT de 65³ son unos 270 000 renglones: fuera del hilo de la interfaz.
        let leida = {
            let ruta = ruta.clone();
            cx.background_executor()
                .spawn(async move { chiaki_media::lut::abrir(&ruta).map(|c| c.tam) })
                .await
        };
        let _ = this.update(cx, |shell, cx| match leida {
            Ok(tam) => {
                tracing::info!("settings: color LUT chosen ({tam}x{tam}x{tam})");
                let ruta = ruta.to_string_lossy().into_owned();
                guardar(shell, cx, |s| {
                    s.set_plus_lut(ruta);
                    crate::plus::aplicar_nitidez(s);
                });
                shell.push_toast(
                    ToastData::new(ToastKind::Success, t!("settings.extras.lut"))
                        .message(t!("settings.extras.lut_in_use", name = nombre)),
                    cx,
                );
            }
            Err(e) => {
                tracing::warn!("settings: color LUT rejected: {e}");
                shell.push_toast(
                    ToastData::new(ToastKind::Danger, t!("settings.extras.lut_failed"))
                        .message(t!("settings.extras.lut_failed_desc")),
                    cx,
                );
            }
        });
    })
    .detach();
}

/// Extra: picks the user's RetroArch shader preset (.slangp) for the capture card viewer. The
/// file is read (not compiled) first: a preset follows its #reference chain and names its
/// shader files, so a wrong file is caught here instead of in the viewer.
#[cfg(windows)]
fn elegir_slang(_shell: &mut AppShell, cx: &mut Context<AppShell>) {
    let rx = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: None,
    });
    cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
        let Ok(Ok(Some(mut rutas))) = rx.await else {
            return;
        };
        let Some(ruta) = rutas.pop() else {
            return;
        };
        let revisado = {
            let ruta = ruta.clone();
            cx.background_executor()
                .spawn(async move { chiaki_captura::slang::revisar(&ruta) })
                .await
        };
        let _ = this.update(cx, |shell, cx| match revisado {
            Ok(pasadas) => {
                tracing::info!("settings: shader preset chosen ({pasadas} passes)");
                let ruta = ruta.to_string_lossy().into_owned();
                let nombre = chiaki_captura::slang::nombre(&ruta);
                guardar(shell, cx, |s| s.set_plus_visor_retro_slang(ruta));
                shell.push_toast(
                    ToastData::new(ToastKind::Success, t!("retro.slang_archivo"))
                        .message(t!("settings.extras.lut_in_use", name = nombre)),
                    cx,
                );
            }
            Err(e) => {
                tracing::warn!("settings: shader preset rejected: {e}");
                shell.push_toast(
                    ToastData::new(ToastKind::Danger, t!("retro.slang_no_sirve"))
                        .message(t!("retro.slang_no_sirve_desc")),
                    cx,
                );
            }
        });
    })
    .detach();
}

/// Abre el selector de archivos, guarda una copia del sonido elegido y lo suena.
fn elegir_sonido(_shell: &mut AppShell, cx: &mut Context<AppShell>) {
    let rx = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some(t!("settings.extras.clip_sound_pick_prompt").into()),
    });
    cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
        let Ok(Ok(Some(mut rutas))) = rx.await else {
            return;
        };
        let Some(ruta) = rutas.pop() else {
            return;
        };
        let nombre = ruta
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        // ffmpeg puede tardar un poco: fuera del hilo de la interfaz.
        let resultado = cx
            .background_executor()
            .spawn(async move { chiaki_plus::clips::poner_propio(&ruta) })
            .await;
        let _ = this.update(cx, |shell, cx| match resultado {
            Ok(()) => {
                guardar(shell, cx, |s| {
                    s.set_plus_clip_sonido_tipo(Sonido::Propio.id().to_owned());
                    s.set_plus_clip_sonido_nombre(nombre.clone());
                });
                sonar(Sonido::Propio);
                shell.push_toast(
                    ToastData::new(ToastKind::Success, t!("settings.extras.clip_sound_kind"))
                        .message(t!("settings.extras.clip_sound_set", name = nombre)),
                    cx,
                );
            }
            Err(e) => {
                shell.push_toast(
                    ToastData::new(ToastKind::Danger, t!("settings.extras.clip_sound_failed"))
                        .message(e.texto()),
                    cx,
                );
            }
        });
    })
    .detach();
}

/// Abre el selector de carpetas de Windows y guarda la elegida.
fn elegir_carpeta(_shell: &mut AppShell, cx: &mut Context<AppShell>) {
    let rx = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some(t!("settings.extras.clips_folder_prompt").into()),
    });
    cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
        let Ok(Ok(Some(mut rutas))) = rx.await else {
            return;
        };
        let Some(carpeta) = rutas.pop() else {
            return;
        };
        // Que se pueda escribir ahí (disco lleno o desconectado, sin permiso, solo lectura):
        // si no, los clips se quedarían donde los deja OBS sin que se note. Fuera del hilo de
        // la interfaz: en una unidad de red puede tardar.
        let prueba = carpeta.clone();
        let escribible = cx
            .background_executor()
            .spawn(async move { chiaki_plus::carpetas::escribible(&prueba) })
            .await;
        let _ = this.update(cx, |shell, cx| {
            let texto = carpeta.display().to_string();
            if let Err(e) = escribible {
                tracing::warn!("settings: clips folder {texto} is not writable: {e}");
                shell.push_toast(
                    ToastData::new(ToastKind::Danger, t!("settings.extras.clips_folder")).message(
                        t!("settings.extras.clips_folder_not_writable", folder = texto),
                    ),
                    cx,
                );
                return;
            }
            guardar(shell, cx, |s| s.set_plus_clips_carpeta(texto.clone()));
            shell.push_toast(
                ToastData::new(ToastKind::Success, t!("settings.extras.clips_folder"))
                    .message(t!("settings.extras.clips_folder_set", folder = texto)),
                cx,
            );
        });
    })
    .detach();
}
