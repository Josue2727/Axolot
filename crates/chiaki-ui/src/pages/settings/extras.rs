// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Ajustes «Extras» (chiaki-plus): grabación continua con OBS, clips con F9, versión
//! TikTok, Discord Rich Presence, nitidez estilo FSR y rendimiento del proceso.

use chiaki_plus::vertical::{Audio, Encuadre};

use crate::app::AppShell;
use crate::components::SelectOption;

use super::{info_row, select_row, slider_row, text_row, toggle_row, Section};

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
    let upscaler = s.plus_upscaler();
    let fuerza = s.plus_nitidez();
    let rendimiento = s.plus_rendimiento();
    drop(s);

    let mut grabacion = Section::new("Recording (OBS)");
    grabacion.push(toggle_row(
        "plus-grabar-siempre",
        "Grabar siempre que juegue",
        Some(
            "Al empezar el stream abre OBS (escena «06 PS5 chiaki») y graba la partida en \
             AV1; al terminar la detiene y cierra OBS si lo abrió chiaki",
        ),
        "obs grabar grabacion record recording partida",
        true,
        config.grabar_siempre,
    ));
    grabacion.push(toggle_row(
        "plus-clips",
        "Clips con F9 (últimos 30 s)",
        Some("Mantiene el búfer de repetición de OBS; F9 en el stream guarda los últimos segundos"),
        "clip f9 replay bufer buffer 30",
        true,
        config.clips,
    ));
    grabacion.push(toggle_row(
        "plus-vertical",
        "Versión TikTok de cada clip",
        Some("Convierte cada clip a vertical 1080×1920 H.264 en D:\\Videos\\OBS\\TikTok"),
        "tiktok vertical shorts reels",
        config.clips,
        config.vertical,
    ));
    grabacion.push(select_row(
        "plus-vertical-encuadre",
        "Encuadre vertical",
        Some("Completo: juego entero sobre fondo difuminado · Ampliado: más grande · Recorte: centro a pantalla completa"),
        "encuadre recorte ampliado completo tiktok",
        config.clips && config.vertical,
        Encuadre::TODOS
            .into_iter()
            .map(|e| {
                let t = match e {
                    Encuadre::Completo => "Completo",
                    Encuadre::Ampliado => "Ampliado",
                    Encuadre::Recorte => "Recorte",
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

    let mut presencia = Section::new("Discord");
    presencia.push(toggle_row(
        "plus-discord",
        "Discord Rich Presence",
        Some("Muestra en tu perfil el juego de la PS5 y el tiempo jugado (Discord, Vesktop o Serein)"),
        "discord rpc presencia rich presence estado",
        true,
        discord,
    ));
    presencia.push(text_row(
        "plus-discord-app-id",
        "ID de la aplicación de Discord",
        Some("Discord Developer Portal → New Application → copia el «Application ID»; sube una imagen llamada «ps5»"),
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
    if discord && app_id.trim().is_empty() {
        presencia.push(info_row(
            "Sin ID de aplicación Discord no muestra nada: hace falta una aplicación propia.",
            "discord id",
        ));
    }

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
    imagen.push(toggle_row(
        "plus-rendimiento",
        "Prioridad de rendimiento",
        Some("Núcleos P del procesador, sin EcoQoS y temporizador de 1 ms (al abrir chiaki)"),
        "rendimiento cpu nucleos ecoqos timer prioridad",
        true,
        rendimiento,
    ));

    vec![grabacion, presencia, imagen]
}

fn chiaki_plus_apagado(upscaler: &str) -> bool {
    matches!(
        upscaler.trim().to_ascii_lowercase().as_str(),
        "off" | "no" | "apagado" | "ninguno"
    )
}
