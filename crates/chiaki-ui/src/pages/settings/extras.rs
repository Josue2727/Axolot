// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Ajustes «Extras» (chiaki-plus): grabación continua con OBS, clips con F9, versión
//! TikTok, Discord Rich Presence, nitidez estilo FSR y rendimiento del proceso.

use chiaki_plus::vertical::{Audio, Encuadre};

use chiaki_i18n::t;

use crate::app::AppShell;
use crate::components::SelectOption;

use super::{action_row, info_row, select_row, slider_row, text_row, toggle_row, Section};

pub(crate) fn sections(
    shell: &mut AppShell,
    _needle: &str,
    cx: &mut gpui::Context<AppShell>,
) -> Vec<Section> {
    let settings = shell.backend.settings().clone();
    let s = settings.lock().unwrap_or_else(|e| e.into_inner());
    let config = chiaki_plus::grabacion::config_de(&s);
    let discord = s.plus_discord();
    let app_id = s.plus_discord_app_id();
    let juego = s.plus_discord_juego();
    let upscaler = s.plus_upscaler();
    let fuerza = s.plus_nitidez();
    let viveza = s.plus_viveza().clamp(0.0, 1.0);
    let atajos = s.plus_atajos_mando();
    let enderezar = s.plus_enderezar();
    let mando_remoto = s.plus_mando_remoto();
    let teclado_remoto = s.plus_teclado_remoto();
    let rendimiento = s.plus_rendimiento();
    let tearing = s.plus_tearing();
    let reacciones = s.plus_reacciones();
    let reacciones_que = s.plus_reacciones_que();
    let reacciones_sens = s.plus_reacciones_sensibilidad();
    let subtitulos = s.plus_subtitulos();
    let idioma = chiaki_plus::grabacion::idioma_de(&s.plus_subtitulos_idioma());
    let resumen = s.plus_resumen();
    let momentos = s.plus_momentos_auto();
    let retencion = s.plus_retencion_dias().clamp(0, 365);
    // Extra: dónde corre whisper y qué haría «Automático» en esta PC.
    let whisper_dispositivo =
        chiaki_plus::subtitulos::Dispositivo::desde(&s.plus_whisper_dispositivo());
    // Con el dispositivo de estos ajustes: `disponible()` los volvería a leer del disco en
    // cada cuadro.
    let whisper = chiaki_plus::subtitulos::disponible_en(
        &chiaki_plus::subtitulos::carpeta(),
        whisper_dispositivo,
    );
    let whisper_auto = whisper.as_ref().map(|w| {
        let auto = chiaki_plus::subtitulos::Whisper {
            dispositivo: chiaki_plus::subtitulos::Dispositivo::Auto,
            ..w.clone()
        };
        match (auto.en_gpu(), w.gpu) {
            (true, Some(chiaki_plus::subtitulos::BackendGpu::Vulkan)) => {
                t!("settings.extras.whisper_device_now_vulkan")
            }
            (true, _) => t!("settings.extras.whisper_device_now_cuda"),
            (false, Some(chiaki_plus::subtitulos::BackendGpu::Cuda)) => {
                t!("settings.extras.whisper_device_now_cuda_no_nvidia")
            }
            (false, _) => t!("settings.extras.whisper_device_now_cpu"),
        }
    });
    let whisper = whisper.is_some();
    let idioma_app = s.plus_idioma();
    let imagen_actual = chiaki_settings::presets::imagen_actual(&s);
    drop(s);

    let mut apariencia = Section::new(t!("settings.extras.section_appearance"));
    apariencia.push(select_row(
        "plus-tema",
        t!("settings.extras.theme"),
        Some(t!("settings.extras.theme_desc")),
        "tema color colores apariencia theme paleta vice azulejo colour palette appearance comunidad community",
        // Extra (rediseño): se elige en Apariencia, con vista previa.
        false,
        crate::theme::paletas()
            .iter()
            .map(|p| SelectOption::new(p.id, p.etiqueta()))
            .collect(),
        crate::theme::actual().id,
        |v, s| {
            crate::theme::usar(v);
            s.set_plus_tema(v.to_string());
        },
    ));
    // Extra: temas de la comunidad (archivos .toml; ver docs/TEMAS.md).
    let cargados = chiaki_settings::temas::de_la_comunidad().len();
    apariencia.push(action_row(
        "plus-temas-carpeta",
        t!("settings.extras.themes_folder"),
        Some(&t!("settings.extras.themes_folder_desc", n = cargados)),
        "temas carpeta comunidad toml personalizar themes folder community custom",
        true,
        t!("settings.extras.open"),
        false,
        crate::temas_comunidad::abrir_carpeta,
    ));
    apariencia.push(action_row(
        "plus-tema-exportar",
        t!("settings.extras.theme_export"),
        Some(t!("settings.extras.theme_export_desc")),
        "exportar tema compartir toml guardar export theme share save",
        true,
        t!("settings.extras.theme_export_button"),
        false,
        crate::temas_comunidad::exportar,
    ));
    // Extra: color del ajolote (la mascota en SVG, crate::mascota).
    let mut ajolotes = vec![SelectOption::new(
        crate::mascota::SEGUN_TEMA,
        t!("mascot.by_theme"),
    )];
    ajolotes.extend(
        crate::mascota::PELAJES
            .iter()
            .map(|p| SelectOption::new(p.id, chiaki_i18n::t(p.nombre))),
    );
    apariencia.push(select_row(
        "plus-ajolote",
        t!("mascot.color"),
        Some(t!("mascot.color_desc")),
        "ajolote axolotl mascota mascot color colour rosa azul jade lavanda dorado blanco pink blue golden white",
        true,
        ajolotes,
        crate::mascota::elegido_id(),
        |v, s| {
            crate::mascota::usar(v);
            s.set_plus_ajolote(if v == crate::mascota::SEGUN_TEMA {
                String::new()
            } else {
                v.to_owned()
            });
        },
    ));
    apariencia.push(select_row(
        "plus-fondo",
        t!("settings.extras.background"),
        Some(t!("settings.extras.background_desc")),
        "fondo inicio imagen pantalla wallpaper background home tema theme galeria gallery foto photo ultimo juego last game",
        // Extra (rediseño): se elige en Apariencia (también «Tu imagen…»).
        false,
        crate::fondos::todos()
            .into_iter()
            .map(|f| SelectOption::new(f.id, f.nombre_visible()))
            .collect(),
        crate::fondos::actual().id,
        |v, s| {
            crate::fondos::usar(v);
            s.set_plus_fondo(v.to_string());
        },
    ));
    let mut idiomas = vec![SelectOption::new("auto", crate::plus::idioma_automatico())];
    idiomas.extend(
        chiaki_i18n::idiomas()
            .iter()
            .map(|i| SelectOption::new(i.id, i.nombre.clone())),
    );
    apariencia.push(select_row(
        "plus-idioma",
        t!("settings.extras.language"),
        Some(t!("settings.extras.language_desc")),
        "idioma language lengua espanol español english ingles inglés traduccion traducción translation translate i18n",
        true,
        idiomas,
        if idioma_app.trim().is_empty() {
            "auto".to_owned()
        } else {
            idioma_app
        },
        |v, s| {
            chiaki_i18n::usar(v);
            s.set_plus_idioma(if v == "auto" {
                String::new()
            } else {
                v.to_owned()
            });
        },
    ));
    apariencia.push(action_row(
        "plus-bienvenida",
        t!("welcome.again"),
        Some(t!("welcome.again_desc")),
        "bienvenida welcome asistente wizard primer arranque first run tour idioma language tema theme empezar",
        true,
        t!("welcome.again_button"),
        false,
        |shell, cx| crate::pages::bienvenida::abrir(shell, cx),
    ));

    let obs = chiaki_plus::obs::instalado();
    let mut grabacion = Section::new(t!("settings.extras.section_recording"));
    grabacion.push(action_row(
        "plus-obs-falta",
        t!("settings.extras.obs_missing"),
        Some(t!("settings.extras.obs_missing_desc")),
        "obs instalar descargar grabar clips directo en vivo tiktok youtube install download record live stream",
        !obs,
        t!("settings.extras.obs_download"),
        false,
        |_, cx| cx.open_url("https://obsproject.com/download"),
    ));
    grabacion.push(toggle_row(
        "plus-grabar-siempre",
        t!("settings.extras.record_always"),
        Some(t!("settings.extras.record_always_desc")),
        "obs grabar grabacion grabación record recording partida match siempre always",
        true,
        config.grabar_siempre,
    ));
    grabacion.push(toggle_row(
        "plus-clips",
        t!("settings.extras.clips"),
        Some(t!("settings.extras.clips_desc")),
        "clip clips f9 replay bufer búfer buffer 30 guardar save",
        true,
        config.clips,
    ));
    grabacion.push(toggle_row(
        "plus-vertical",
        t!("settings.extras.vertical"),
        Some(t!("settings.extras.vertical_desc")),
        "tiktok vertical shorts reels youtube versiones versions",
        config.clips,
        config.vertical,
    ));
    grabacion.push(select_row(
        "plus-vertical-encuadre",
        t!("settings.extras.framing"),
        Some(t!("settings.extras.framing_desc")),
        "encuadre recorte ampliado completo tiktok framing crop zoom full",
        config.clips && config.vertical,
        Encuadre::TODOS
            .into_iter()
            .map(|e| {
                let t = match e {
                    Encuadre::Recorte => t!("settings.extras.framing_crop"),
                    Encuadre::Completo => t!("settings.extras.framing_whole"),
                    Encuadre::Ampliado => t!("settings.extras.framing_zoomed"),
                };
                SelectOption::new(e.nombre(), t)
            })
            .collect(),
        config.encuadre.nombre().to_string(),
        |v, s| s.set_plus_vertical_encuadre(v.to_string()),
    ));
    grabacion.push(select_row(
        "plus-vertical-audio",
        t!("settings.extras.vertical_audio"),
        None,
        "audio micro microfono micrófono mic microphone juego game discord tiktok vertical",
        config.clips && config.vertical,
        Audio::TODOS
            .into_iter()
            .map(|a| {
                let t = match a {
                    Audio::JuegoMicro => t!("settings.extras.vertical_audio_game_mic"),
                    Audio::Juego => t!("settings.extras.vertical_audio_game"),
                    Audio::Todo => t!("settings.extras.vertical_audio_all"),
                };
                SelectOption::new(a.nombre(), t)
            })
            .collect(),
        config.audio.nombre().to_string(),
        |v, s| s.set_plus_vertical_audio(v.to_string()),
    ));

    grabacion.push(action_row(
        "plus-capturadora",
        t!("settings.extras.capture_card"),
        // El visor de Linux tiene menos funciones: su descripción no promete las que faltan.
        Some(if cfg!(windows) {
            t!("settings.extras.capture_card_desc")
        } else {
            t!("settings.extras.capture_card_desc_linux")
        }),
        "capturadora hdmi cable captura usb ms2130 capture card viewer visor",
        true,
        t!("settings.extras.open"),
        false,
        abrir_capturadora,
    ));

    grabacion.push(toggle_row(
        "plus-subtitulos",
        t!("settings.extras.subtitles"),
        Some(if whisper {
            t!("settings.extras.subtitles_desc")
        } else {
            t!("settings.extras.subtitles_missing")
        }),
        "subtitulos subtítulos subtitles whisper transcribir transcribe captions srt tiktok",
        config.clips && config.vertical,
        subtitulos,
    ));
    grabacion.push(select_row(
        "plus-subtitulos-idioma",
        t!("settings.extras.subtitles_language"),
        None,
        "idioma subtitulos subtítulos lengua language subtitles",
        config.clips && config.vertical && subtitulos,
        vec![
            SelectOption::new("es", t!("settings.extras.subtitles_language_es")),
            SelectOption::new("en", t!("settings.extras.subtitles_language_en")),
            SelectOption::new("pt", t!("settings.extras.subtitles_language_pt")),
            SelectOption::new("auto", t!("settings.extras.subtitles_language_auto")),
        ],
        idioma.to_string(),
        |v, s| s.set_plus_subtitulos_idioma(v.to_string()),
    ));
    // Extra: whisper en la GPU o en el procesador.
    let whisper_desc = match whisper_auto {
        Some(ahora) => format!("{} {}", t!("settings.extras.whisper_device_desc"), ahora),
        None => t!("settings.extras.subtitles_missing").to_string(),
    };
    grabacion.push(select_row(
        "plus-whisper-dispositivo",
        t!("settings.extras.whisper_device"),
        Some(whisper_desc.as_str()),
        "whisper gpu cpu procesador tarjeta grafica gráfica cuda vulkan nvidia subtitulos subtítulos device processor",
        config.clips && config.vertical && subtitulos && whisper,
        vec![
            SelectOption::new("auto", t!("settings.extras.whisper_device_auto")),
            SelectOption::new("gpu", t!("settings.extras.whisper_device_gpu")),
            SelectOption::new("cpu", t!("settings.extras.whisper_device_cpu")),
        ],
        whisper_dispositivo.clave().to_string(),
        |v, s| s.set_plus_whisper_dispositivo(v.to_string()),
    ));
    grabacion.push(toggle_row(
        "plus-resumen",
        t!("settings.extras.summary"),
        Some(t!("settings.extras.summary_desc")),
        "resumen highlights recopilacion recopilación partida match summary youtube",
        config.grabar_siempre,
        resumen,
    ));
    grabacion.push(toggle_row(
        "plus-momentos",
        t!("settings.extras.moments"),
        Some(t!("settings.extras.moments_desc")),
        "momentos mejores highlights automatico automático clips redes tiktok shorts reels whisper best moments automatic",
        true,
        momentos,
    ));
    grabacion.push(slider_row(
        "plus-retencion",
        t!("settings.extras.retention"),
        Some(t!("settings.extras.retention_desc")),
        "retencion retención borrar antiguas espacio disco papelera dias días delete old retention recycle bin days disk space",
        config.grabar_siempre,
        retencion as f64,
        0.0,
        90.0,
        1.0,
        if retencion == 0 {
            t!("settings.extras.retention_never").to_owned()
        } else {
            t!("settings.extras.retention_days", n = retencion)
        },
        |v, s| s.set_plus_retencion_dias(v.round() as i64),
    ));
    grabacion.push(select_row(
        "plus-partida-calidad",
        t!("settings.extras.match_quality"),
        Some(t!("settings.extras.match_quality_desc")),
        "calidad partida completa comprimir espacio disco ligera quality full match compress size disk space",
        config.grabar_siempre,
        chiaki_plus::comprimir::opciones()
            .into_iter()
            .map(|(c, t)| SelectOption::new(c.to_string(), t))
            .collect(),
        config.partida_calidad.to_string(),
        |v, s| {
            let c = v
                .parse()
                .unwrap_or(i64::from(chiaki_plus::comprimir::POR_DEFECTO));
            s.set_plus_partida_calidad(c);
        },
    ));

    grabacion.push(toggle_row(
        "plus-reacciones",
        t!("settings.extras.reactions"),
        Some(t!("settings.extras.reactions_desc")),
        "momentos automaticos automáticos reaccion reacción grito risa clip auto highlight automatic reactions shout laugh",
        config.clips,
        reacciones,
    ));
    {
        use chiaki_plus::reacciones::juez::{Que, Sensibilidad};
        let que = [
            t!("settings.extras.reactions_what_all"),
            t!("settings.extras.reactions_what_laughs"),
            t!("settings.extras.reactions_what_shouts"),
        ];
        let actual = Que::IDS[Que::IDS
            .iter()
            .position(|&i| Que::desde(i) == Que::desde(&reacciones_que))
            .unwrap_or(0)];
        grabacion.push(select_row(
            "plus-reacciones-que",
            t!("settings.extras.reactions_what"),
            None,
            "reaccion reacción risa grito risas gritos que cuenta laugh shout what counts reaction",
            config.clips && reacciones,
            Que::IDS
                .iter()
                .zip(que)
                .map(|(&id, nombre)| SelectOption::new(id, nombre))
                .collect(),
            actual,
            |v, s| s.set_plus_reacciones_que(v.to_owned()),
        ));
        let niveles = [
            t!("settings.extras.reactions_low"),
            t!("settings.extras.reactions_medium"),
            t!("settings.extras.reactions_high"),
        ];
        let actual = Sensibilidad::IDS[Sensibilidad::IDS
            .iter()
            .position(|&i| Sensibilidad::desde(i) == Sensibilidad::desde(&reacciones_sens))
            .unwrap_or(1)];
        grabacion.push(select_row(
            "plus-reacciones-sensibilidad",
            t!("settings.extras.reactions_sensitivity"),
            Some(t!("settings.extras.reactions_sensitivity_desc")),
            "sensibilidad reaccion reacción baja media alta sensitivity reaction low medium high",
            config.clips && reacciones,
            Sensibilidad::IDS
                .iter()
                .zip(niveles)
                .map(|(&id, nombre)| SelectOption::new(id, nombre))
                .collect(),
            actual,
            |v, s| s.set_plus_reacciones_sensibilidad(v.to_owned()),
        ));
        // El modelo de sonidos: se ve solo mientras no está listo.
        let aviso = match chiaki_plus::sonidos::estado() {
            chiaki_plus::sonidos::Estado::Listo => None,
            chiaki_plus::sonidos::Estado::Bajando => {
                Some(t!("settings.extras.reactions_model_downloading"))
            }
            chiaki_plus::sonidos::Estado::Falta => {
                Some(t!("settings.extras.reactions_model_missing"))
            }
            chiaki_plus::sonidos::Estado::Error(_) => {
                Some(t!("settings.extras.reactions_model_error"))
            }
        };
        let mut fila = info_row(aviso.unwrap_or(""), "modelo sonidos model sound yamnet");
        fila.visible = config.clips && reacciones && aviso.is_some();
        grabacion.push(fila);
    }

    if !obs {
        // Sin OBS solo se ve el aviso de arriba.
        for r in grabacion.rows.iter_mut().skip(1) {
            r.visible = false;
        }
    }

    let mut presencia = Section::new(t!("settings.extras.section_discord"));
    presencia.push(toggle_row(
        "plus-discord",
        t!("settings.extras.discord"),
        Some(t!("settings.extras.discord_desc")),
        "discord rpc presencia rich presence estado status playing jugando",
        true,
        discord,
    ));
    presencia.push(text_row(
        "plus-discord-app-id",
        t!("settings.extras.discord_app_id"),
        Some(t!("settings.extras.discord_app_id_desc")),
        "discord id aplicacion aplicación application propio own custom",
        discord,
        app_id.clone(),
        "123456789012345678",
        cx.global_mut::<super::SettingsUiState>()
            .plus_app_id_focus
            .clone(),
        |v, s| {
            let id: String = v.chars().filter(|c| c.is_ascii_digit()).collect();
            s.set_plus_discord_app_id(id);
        },
    ));
    presencia.push(text_row(
        "plus-discord-juego",
        t!("settings.extras.discord_game"),
        Some(t!("settings.extras.discord_game_desc")),
        "discord juego gta vi fijo game shown fixed",
        discord,
        juego,
        chiaki_plus::presencia::pista_juego(),
        cx.global_mut::<super::SettingsUiState>()
            .plus_juego_focus
            .clone(),
        |v, s| s.set_plus_discord_juego(v.trim().to_owned()),
    ));

    let mut imagen = Section::new(t!("settings.extras.section_image"));
    imagen.push(super::mis_presets::fila_imagen(imagen_actual));
    imagen.push(select_row(
        "plus-upscaler",
        t!("settings.extras.sharpening"),
        Some(t!("settings.extras.sharpening_desc")),
        "fsr cas nitidez sharpen sharpening sharpness escalado upscaler scaling video",
        true,
        vec![
            SelectOption::new("fsr", t!("settings.extras.sharpening_on")),
            SelectOption::new("off", t!("settings.extras.sharpening_off")),
        ],
        if chiaki_plus_apagado(&upscaler) {
            "off"
        } else {
            "fsr"
        }
        .to_string(),
        |v, s| {
            s.set_plus_upscaler(v.to_string());
            crate::plus::aplicar_nitidez(s);
        },
    ));
    imagen.push(slider_row(
        "plus-nitidez",
        t!("settings.extras.sharpening_strength"),
        Some(t!("settings.extras.sharpening_strength_desc")),
        "fsr cas nitidez fuerza sharpen sharpening strength",
        !chiaki_plus_apagado(&upscaler),
        fuerza,
        0.0,
        1.0,
        0.05,
        format!("{fuerza:.2}"),
        |v, s| {
            s.set_plus_nitidez((v * 20.0).round() / 20.0);
            crate::plus::aplicar_nitidez(s);
        },
    ));
    imagen.push(slider_row(
        "plus-viveza",
        t!("settings.extras.vibrance"),
        Some(t!("settings.extras.vibrance_desc")),
        "color viveza saturacion saturación vibrance saturation colores vivos colors",
        true,
        viveza,
        0.0,
        1.0,
        0.05,
        if viveza == 0.0 {
            t!("settings.extras.vibrance_faithful").to_owned()
        } else {
            format!("{viveza:.2}")
        },
        |v, s| {
            s.set_plus_viveza((v * 20.0).round() / 20.0);
            crate::plus::aplicar_nitidez(s);
        },
    ));
    // Extra (Linux): tearing y rendimiento son del sink de D3D11 y de Windows; la nitidez y la
    // viveza de arriba sí existen en Linux (sombreador de gpui).
    let solo_win_plus_upscaler = imagen.filas();
    imagen.push(toggle_row(
        "plus-tearing",
        t!("settings.extras.tearing"),
        Some(t!("settings.extras.tearing_desc")),
        "tearing vsync latencia latency refresco refresh freesync vrr",
        true,
        tearing,
    ));
    imagen.push(toggle_row(
        "plus-rendimiento",
        t!("settings.extras.performance"),
        Some(t!("settings.extras.performance_desc")),
        "rendimiento cpu nucleos núcleos ecoqos timer temporizador prioridad performance priority cores",
        true,
        rendimiento,
    ));
    imagen.solo_windows(solo_win_plus_upscaler);

    let mut mando = Section::new(t!("settings.extras.section_controller"));
    mando.push(toggle_row(
        "plus-enderezar",
        t!("settings.extras.straighten"),
        Some(t!("settings.extras.straighten_desc_off")),
        "mando control controller palanca stick joystick torcido desvio desvío derecha recto enderezar straighten drift calibrar calibrate 8bitdo",
        true,
        enderezar,
    ));
    mando.push(toggle_row(
        "plus-atajos-mando",
        t!("settings.extras.ps5_buttons"),
        Some(t!("settings.extras.ps5_buttons_desc")),
        "mando control controller 8bitdo xbox xinput touchpad panel tactil táctil boton botón button ps crear create share select",
        true,
        atajos,
    ));
    let solo_win_plus_mando_remoto = mando.filas(); // Extra (Linux): ver Section::solo_windows
    mando.push(toggle_row(
        "plus-mando-remoto",
        t!("settings.extras.remote_controller"),
        Some(t!("settings.extras.remote_controller_desc")),
        "mando control controller 8bitdo xbox capturadora capture card remote play sin video botones buttons encender wake computadora computer pc",
        true,
        mando_remoto,
    ));
    mando.push(toggle_row(
        "plus-teclado-remoto",
        t!("settings.extras.remote_keyboard"),
        Some(t!("settings.extras.remote_keyboard_desc")),
        "teclado keyboard capturadora capture card teclas keys jugar play remote play",
        true,
        teclado_remoto,
    ));
    mando.solo_windows(solo_win_plus_mando_remoto);

    // Extra: opciones nuevas, cada una con su interruptor.
    super::opciones::imagen(shell, &mut imagen);
    super::opciones::mando(shell, &mut mando);
    super::opciones::clips(
        shell,
        &mut grabacion,
        cx.global_mut::<super::SettingsUiState>()
            .plus_clip_plantilla_focus
            .clone(),
    );
    let inicio = super::opciones::inicio(shell);
    let control = super::opciones::control(
        shell,
        cx.global_mut::<super::SettingsUiState>()
            .plus_control_puerto_focus
            .clone(),
    );
    let mut visor = super::opciones::visor(shell);
    // Extra (Linux): el visor de Linux todavía no tiene estas opciones (siempre encima, escalado
    // entero, formato de la captura de F12).
    visor.solo_windows(0);
    // Extra: Xbox Remote Play (en pruebas).
    vec![
        inicio,
        apariencia,
        grabacion,
        presencia,
        control,
        imagen,
        visor,
        mando,
        super::xbox::section(),
    ]
}

fn chiaki_plus_apagado(upscaler: &str) -> bool {
    matches!(
        upscaler.trim().to_ascii_lowercase().as_str(),
        "off" | "no" | "apagado" | "ninguno"
    )
}

/// Abre el visor de la capturadora (`axolot --capturadora`) en su propio proceso.
pub(crate) fn abrir_capturadora(shell: &mut AppShell, cx: &mut gpui::Context<AppShell>) {
    let r = std::env::current_exe()
        .and_then(|exe| std::process::Command::new(exe).arg("--capturadora").spawn());
    let t = match r {
        Ok(_) => crate::components::ToastData::new(
            crate::components::ToastKind::Info,
            t!("settings.extras.capture_opening"),
        ),
        Err(e) => crate::components::ToastData::new(
            crate::components::ToastKind::Danger,
            t!("settings.extras.capture_open_failed"),
        )
        .message(e.to_string()),
    };
    shell.push_toast(t, cx);
}
