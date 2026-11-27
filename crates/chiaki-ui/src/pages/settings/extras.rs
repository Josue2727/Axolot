// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Ajustes «Extras» (chiaki-plus): grabación continua con OBS, clips con F9, versión
//! TikTok, Discord Rich Presence, nitidez estilo FSR y rendimiento del proceso.

use chiaki_plus::vertical::{Audio, Encuadre};

use crate::app::AppShell;
use crate::components::SelectOption;

use super::{action_row, select_row, slider_row, text_row, toggle_row, Section};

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
    let rendimiento = s.plus_rendimiento();
    let tearing = s.plus_tearing();
    let reacciones = s.plus_reacciones();
    let margen = s.plus_reacciones_margen();
    let subtitulos = s.plus_subtitulos();
    let idioma = chiaki_plus::grabacion::idioma_de(&s.plus_subtitulos_idioma());
    let resumen = s.plus_resumen();
    let momentos = s.plus_momentos_auto();
    let retencion = s.plus_retencion_dias().clamp(0, 365);
    let whisper = chiaki_plus::subtitulos::disponible().is_some();
    let idioma_app = s.plus_idioma();
    drop(s);

    let mut apariencia = Section::new("Appearance");
    apariencia.push(select_row(
        "plus-tema",
        "Tema de color",
        Some("Colores de toda la app; se aplican al momento"),
        "tema color colores apariencia theme paleta vice azulejo",
        true,
        crate::theme::paletas()
            .iter()
            .map(|p| SelectOption::new(p.id, chiaki_i18n::t(p.nombre)))
            .collect(),
        crate::theme::actual().id,
        |v, s| {
            crate::theme::usar(v);
            s.set_plus_tema(v.to_string());
        },
    ));
    let mut idiomas = vec![SelectOption::new("auto", chiaki_i18n::t!("language.auto"))];
    idiomas.extend(
        chiaki_i18n::idiomas()
            .iter()
            .map(|i| SelectOption::new(i.id, i.nombre.clone())),
    );
    apariencia.push(select_row(
        "plus-idioma",
        "Idioma / Language",
        Some("Las traducciones están en locales/*.toml: cualquiera puede ayudar"),
        "idioma language lengua espanol english traduccion i18n",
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

    let obs = chiaki_plus::obs::instalado();
    let mut grabacion = Section::new("Recording (OBS)");
    grabacion.push(action_row(
        "plus-obs-falta",
        "OBS Studio no está instalado",
        Some(
            "Grabar, los clips con F9, las versiones para TikTok/YouTube y el directo usan OBS \
             Studio (gratis). Instálalo y vuelve a abrir esta página para activarlos",
        ),
        "obs instalar descargar grabar clips directo tiktok youtube",
        !obs,
        "Descargar OBS",
        false,
        |_, cx| cx.open_url("https://obsproject.com/download"),
    ));
    grabacion.push(toggle_row(
        "plus-grabar-siempre",
        "Grabar siempre que juegue",
        Some(
            "Graba la partida entera en AV1 (unos 12 GB por hora). Apagado: solo clips. Al \
             terminar la detiene y cierra OBS si lo abrió chiaki",
        ),
        "obs grabar grabacion record recording partida",
        true,
        config.grabar_siempre,
    ));
    grabacion.push(toggle_row(
        "plus-clips",
        "Clips con F9",
        Some("OBS guarda los últimos 5 min en RAM, no en disco. Con la capturadora, F9 pregunta cuántos segundos (15 s a 5 min); en el stream guarda 30 s"),
        "clip f9 replay bufer buffer 30",
        true,
        config.clips,
    ));
    grabacion.push(toggle_row(
        "plus-vertical",
        "Versiones TikTok y YouTube de cada clip",
        Some("Vertical 1080×1920 (TikTok, Reels, Shorts) y 16:9 a 1440p (YouTube), cada una en su carpeta"),
        "tiktok vertical shorts reels",
        config.clips,
        config.vertical,
    ));
    grabacion.push(select_row(
        "plus-vertical-encuadre",
        "Encuadre vertical",
        Some("Pantalla completa: el centro llena el vertical · Juego entero o ampliado: sobre fondo difuminado"),
        "encuadre recorte ampliado completo tiktok",
        config.clips && config.vertical,
        Encuadre::TODOS
            .into_iter()
            .map(|e| {
                let t = match e {
                    Encuadre::Recorte => "Pantalla completa",
                    Encuadre::Completo => "Juego entero",
                    Encuadre::Ampliado => "Ampliado",
                };
                SelectOption::new(e.nombre(), t)
            })
            .collect(),
        config.encuadre.nombre().to_string(),
        |v, s| s.set_plus_vertical_encuadre(v.to_string()),
    ));
    grabacion.push(select_row(
        "plus-vertical-audio",
        "Audio del vertical",
        None,
        "audio micro microfono tiktok",
        config.clips && config.vertical,
        Audio::TODOS
            .into_iter()
            .map(|a| {
                let t = match a {
                    Audio::JuegoMicro => "Juego + micrófono",
                    Audio::Juego => "Solo juego",
                    Audio::Todo => "Todo (incluye voces de Discord)",
                };
                SelectOption::new(a.nombre(), t)
            })
            .collect(),
        config.audio.nombre().to_string(),
        |v, s| s.set_plus_vertical_audio(v.to_string()),
    ));

    grabacion.push(action_row(
        "plus-capturadora",
        "Jugar por capturadora HDMI",
        Some(
            "Visor de baja latencia de la capturadora USB, con la misma grabación, clips y \
             Discord (F11 pantalla completa, F2 colores, F3 modo limpio, Ctrl+Q salir)",
        ),
        "capturadora hdmi cable captura usb ms2130",
        true,
        "Abrir",
        false,
        abrir_capturadora,
    ));

    grabacion.push(toggle_row(
        "plus-subtitulos",
        "Subtítulos automáticos en la versión TikTok",
        Some(if whisper {
            "Transcribe tu micrófono con whisper en este PC (nada sale de aquí) y los incrusta; \
             el .srt queda al lado"
        } else {
            "Falta whisper.cpp en la carpeta «whisper» junto a axolot.exe"
        }),
        "subtitulos whisper transcribir captions srt tiktok",
        config.clips && config.vertical,
        subtitulos,
    ));
    grabacion.push(select_row(
        "plus-subtitulos-idioma",
        "Idioma de los subtítulos",
        None,
        "idioma subtitulos lengua",
        config.clips && config.vertical && subtitulos,
        vec![
            SelectOption::new("es", "Español"),
            SelectOption::new("en", "Inglés"),
            SelectOption::new("pt", "Portugués"),
            SelectOption::new("auto", "Detectar solo"),
        ],
        idioma.to_string(),
        |v, s| s.set_plus_subtitulos_idioma(v.to_string()),
    ));
    grabacion.push(toggle_row(
        "plus-resumen",
        "Resumen automático de la partida",
        Some(
            "Al terminar, si hubo 2 o más momentos (F9 o reacciones), junta esos tramos en \
             «… resumen.mp4» junto a la grabación",
        ),
        "resumen highlights recopilacion partida youtube",
        config.grabar_siempre,
        resumen,
    ));
    grabacion.push(toggle_row(
        "plus-momentos",
        "Buscar los mejores momentos al terminar (desactivado)",
        Some(
            "Solo con partidas grabadas enteras (Grabar siempre o Grabar en el menú), no con \
             clips sueltos. Al parar la grabación, en segundo plano: mide tu micrófono, las \
             voces de Discord, el sonido del juego y los cortes de imagen; elige los mejores \
             tramos de ~30 s (gritos, risas, golpes, tus F9) y corta hasta 3 clips horizontales \
             y verticales con subtítulos en «Redes» junto a tus grabaciones. Usa GPU y CPU unos \
             minutos con prioridad baja (se puede notar si vuelves a jugar enseguida) y no toca \
             la grabación original. Avisa al terminar.",
        ),
        "momentos mejores highlights automatico clips redes tiktok shorts reels whisper",
        true,
        momentos,
    ));
    grabacion.push(slider_row(
        "plus-retencion",
        "Borrar partidas completas antiguas",
        Some(
            "Manda a la Papelera las grabaciones completas hechas por chiaki con más días que \
             estos (0 = nunca). Nunca toca clips, resúmenes, TikTok ni tus grabaciones de PC",
        ),
        "retencion borrar antiguas espacio disco papelera dias",
        config.grabar_siempre,
        retencion as f64,
        0.0,
        90.0,
        1.0,
        if retencion == 0 {
            "Nunca".to_owned()
        } else {
            format!("{retencion} días")
        },
        |v, s| s.set_plus_retencion_dias(v.round() as i64),
    ));
    grabacion.push(select_row(
        "plus-partida-calidad",
        "Calidad de la partida completa",
        Some(
            "Al terminar, la partida se recomprime en AV1 en segundo plano para ocupar menos \
             (≈35–60 % del tamaño). Los clips de 30 s, resúmenes y versiones TikTok/YouTube \
             quedan en la calidad original",
        ),
        "calidad partida completa comprimir espacio disco ligera",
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
        "Momentos automáticos (reacciones)",
        Some(
            "Si gritas, ríes o celebras muy por encima de tu voz normal, guarda un clip solo              (5 s después, para incluir lo que sigue). Solo se mide el volumen del micrófono",
        ),
        "momentos automaticos reaccion grito risa clip auto highlight",
        config.clips,
        reacciones,
    ));
    grabacion.push(slider_row(
        "plus-reacciones-margen",
        "Sensibilidad de las reacciones",
        Some("dB por encima de tu voz normal: menos = salta más fácil"),
        "sensibilidad reaccion margen db",
        config.clips && reacciones,
        margen,
        10.0,
        30.0,
        1.0,
        format!("{margen:.0} dB"),
        |v, s| s.set_plus_reacciones_margen(v.round()),
    ));

    if !obs {
        // Sin OBS solo se ve el aviso de arriba.
        for r in grabacion.rows.iter_mut().skip(1) {
            r.visible = false;
        }
    }

    let mut presencia = Section::new("Discord");
    presencia.push(toggle_row(
        "plus-discord",
        "Discord Rich Presence",
        Some("«Jugando a <juego>» con el icono oficial: el juego de la PS5 se busca en la lista pública de Discord (como GTA-VI-RPC)"),
        "discord rpc presencia rich presence estado",
        true,
        discord,
    ));
    presencia.push(text_row(
        "plus-discord-app-id",
        "ID propio de Discord (opcional)",
        Some("Solo para el menú de la PS5 y juegos que Discord no conoce: Developer Portal → New Application → «Application ID» (imagen «ps5»)"),
        "discord id aplicacion application",
        discord,
        app_id.clone(),
        "123456789012345678",
        cx.global_mut::<super::SettingsUiState>().plus_app_id_focus.clone(),
        |v, s| {
            let id: String = v.chars().filter(|c| c.is_ascii_digit()).collect();
            s.set_plus_discord_app_id(id);
        },
    ));
    presencia.push(text_row(
        "plus-discord-juego",
        "Juego que se muestra",
        Some("La PS5 ya no dice a qué juegas: se muestra este (como GTA-VI-RPC). Vacío = ninguno"),
        "discord juego gta vi fijo",
        discord,
        juego,
        chiaki_plus::presencia::pista_juego(),
        cx.global_mut::<super::SettingsUiState>()
            .plus_juego_focus
            .clone(),
        |v, s| s.set_plus_discord_juego(v.trim().to_owned()),
    ));

    let mut imagen = Section::new("Image & performance");
    imagen.push(select_row(
        "plus-upscaler",
        "Nitidez del video (estilo FSR)",
        Some("Escalado Catmull-Rom + AMD CAS sobre la luma; casi gratis en la GPU"),
        "fsr cas nitidez sharpen escalado upscaler",
        true,
        vec![
            SelectOption::new("fsr", "Activada"),
            SelectOption::new("off", "Apagada"),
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
        "Fuerza de la nitidez",
        Some("0,2 es suave; por encima de 0,6 se nota el ruido de compresión"),
        "fsr cas nitidez fuerza sharpen",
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
        "Viveza del color",
        Some(
            "Satura los colores apagados sin quemar los intensos. 0 = fiel a la PS5; \
             la matriz de color (BT.709) y el tramado anti-bandas van siempre",
        ),
        "color viveza saturacion vibrance colores vivos",
        true,
        viveza,
        0.0,
        1.0,
        0.05,
        if viveza == 0.0 {
            "Fiel".to_owned()
        } else {
            format!("{viveza:.2}")
        },
        |v, s| {
            s.set_plus_viveza((v * 20.0).round() / 20.0);
            crate::plus::aplicar_nitidez(s);
        },
    ));
    imagen.push(toggle_row(
        "plus-tearing",
        "Presentar sin esperar al refresco",
        Some("Con vsync apagado, cada frame sale en cuanto llega (menos latencia); FreeSync evita el corte"),
        "tearing vsync latencia refresco freesync vrr",
        true,
        tearing,
    ));
    imagen.push(toggle_row(
        "plus-rendimiento",
        "Prioridad de rendimiento",
        Some("Núcleos P del procesador, sin EcoQoS y temporizador de 1 ms (al abrir chiaki)"),
        "rendimiento cpu nucleos ecoqos timer prioridad",
        true,
        rendimiento,
    ));

    let mut mando = Section::new("Controller (Xbox / 8BitDo)");
    mando.push(toggle_row(
        "plus-enderezar",
        "Enderezar palancas torcidas",
        Some(
            "Si al empujar recto el mando marca algo de lado (el personaje se va abriendo o la \
             cámara gira sola), chiaki lo endereza cerca de arriba, abajo, izquierda y derecha. \
             Las diagonales y el apuntado fino no cambian. Cuánto se tuerce queda en el log",
        ),
        "mando palanca stick torcido desvio derecha recto enderezar drift calibrar 8bitdo",
        true,
        enderezar,
    ));
    mando.push(toggle_row(
        "plus-atajos-mando",
        "Botones de PS5 en mandos Xbox / 8BitDo",
        Some(
            "Select = panel táctil (tocar o mantener) · Select + Start = botón PS · \
             Select + Y = Crear. Los mandos de Sony no cambian",
        ),
        "mando 8bitdo xbox xinput touchpad panel tactil boton ps crear share select",
        true,
        atajos,
    ));
    mando.push(toggle_row(
        "plus-mando-remoto",
        "Mando del PC con la capturadora",
        Some(
            "Con la capturadora, los botones del mando del PC llegan a la PS5 por Remote Play \
             sin vídeo (la imagen sigue por HDMI). Se conecta al pulsar un botón y enciende \
             la PS5 si está en reposo",
        ),
        "mando 8bitdo xbox capturadora remote play sin video botones encender",
        true,
        mando_remoto,
    ));

    vec![apariencia, grabacion, presencia, imagen, mando]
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
            "Abriendo la capturadora…",
        ),
        Err(e) => crate::components::ToastData::new(
            crate::components::ToastKind::Danger,
            "No se pudo abrir la capturadora",
        )
        .message(e.to_string()),
    };
    shell.push_toast(t, cx);
}
