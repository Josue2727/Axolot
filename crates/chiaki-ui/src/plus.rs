// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Puente con `chiaki-plus`: grabación continua con OBS, clips (F9), versión TikTok y
//! Discord Rich Presence. Los hilos viven en `chiaki-plus`; aquí solo se les avisa del
//! inicio/fin del stream y se recogen sus avisos como toasts.

use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

use chiaki_plus::grabacion::{self, Grabacion};
use chiaki_plus::presencia::Presencia;

use crate::backend::sessions::{video_profile_for, ConnectRequest};
use crate::backend::Backend;
use crate::components::{ToastData, ToastKind};

static GRABACION: OnceLock<Grabacion> = OnceLock::new();
static PRESENCIA: OnceLock<Presencia> = OnceLock::new();
static ACTIVA: AtomicBool = AtomicBool::new(false);
static REACCIONES: std::sync::Mutex<Option<chiaki_plus::reacciones::Reacciones>> =
    std::sync::Mutex::new(None);
static CONECTAR: OnceLock<String> = OnceLock::new();

/// `chiaki --conectar <consola>`: al abrir, ir directo al stream de esa consola (acceso
/// directo «Jugar PS5»). Vale el apodo registrado (PS5-123) o una IP.
pub fn conectar_al_abrir(consola: String) {
    let _ = CONECTAR.set(consola);
}

/// Consola pedida con `--conectar`, ya resuelta.
pub fn consola_al_abrir(settings: &chiaki_settings::Settings) -> Option<crate::backend::HostId> {
    resolver(CONECTAR.get()?, settings)
}

fn resolver(pedida: &str, settings: &chiaki_settings::Settings) -> Option<crate::backend::HostId> {
    let pedida = pedida.trim();
    let por_nombre = settings
        .registered_hosts()
        .into_iter()
        .find(|h| h.server_nickname.eq_ignore_ascii_case(pedida))
        .or_else(|| {
            // Sin nombre exacto y una sola consola registrada: esa.
            let todas = settings.registered_hosts();
            (todas.len() == 1 && pedida.parse::<IpAddr>().is_err()).then(|| todas[0])
        });
    match por_nombre {
        Some(h) => Some(crate::backend::HostId::Registered {
            mac: *h.server_mac.mac(),
        }),
        None if pedida.parse::<IpAddr>().is_ok() => Some(crate::backend::HostId::Address {
            host: pedida.to_owned(),
        }),
        None => {
            tracing::warn!("plus: --conectar «{pedida}»: no hay consola registrada con ese nombre");
            None
        }
    }
}

/// «Remote Play · 1080p60 · 100 Mbps».
pub fn modo(alto: u32, fps: u32, kbps: u32, remoto: bool) -> String {
    let via = if remoto {
        "Remote Play por internet"
    } else {
        "Remote Play"
    };
    format!("{via} · {alto}p{fps} · {} Mbps", kbps.div_ceil(1000))
}

/// El stream ya muestra video. `request = None` en el stream de prueba.
pub fn al_conectar(backend: &Backend, request: Option<&ConnectRequest>) {
    if ACTIVA.swap(true, Ordering::SeqCst) {
        return;
    }
    let s = backend.settings().lock().unwrap_or_else(|e| e.into_inner());
    aplicar_nitidez(&s);
    let config = grabacion::config_de(&s);
    let g: &'static Grabacion = GRABACION.get_or_init(Grabacion::nueva);
    g.sesion_iniciada(config);
    *REACCIONES.lock().unwrap_or_else(|e| e.into_inner()) = grabacion::reacciones_de(&s, g);
    if !s.plus_discord() {
        return;
    }
    let Some(req) = request else {
        return;
    };
    let Ok(ip) = req.host.parse::<IpAddr>() else {
        // PSN (sin IP local): la consola no responde al descubrimiento.
        return;
    };
    let p = video_profile_for(req, &s);
    let remoto = matches!(req.link, crate::backend::sessions::LinkQuality::Remote);
    let texto = modo(p.height, p.max_fps, p.bitrate, remoto);
    let app_id = s.plus_discord_app_id();
    drop(s);
    PRESENCIA
        .get_or_init(|| Presencia::nueva(app_id))
        .sesion_iniciada(Some(ip), req.ps5, texto);
}

/// Fuerza de la nitidez estilo FSR según los ajustes (`plus/upscaler` = `off` la apaga).
pub fn fuerza_nitidez(s: &chiaki_settings::Settings) -> f32 {
    match s.plus_upscaler().trim().to_ascii_lowercase().as_str() {
        "off" | "no" | "apagado" | "ninguno" => 0.0,
        _ => s.plus_nitidez().clamp(0.0, 1.0) as f32,
    }
}

/// Lleva la nitidez al render (vale en caliente, también desde Ajustes).
pub fn aplicar_nitidez(s: &chiaki_settings::Settings) {
    let f = fuerza_nitidez(s);
    #[cfg(windows)]
    {
        chiaki_render::gpu_sink::sys::set_nitidez(f);
        chiaki_render::gpu_sink::sys::set_tearing(s.plus_tearing());
        chiaki_render::gpu_sink::sys::set_viveza(s.plus_viveza() as f32);
    }
    chiaki_input::atajos::set_activos(s.plus_atajos_mando());
    tracing::info!(
        "plus: nitidez del video {f:.2} · viveza {:.2} · sin espera de refresco: {}",
        s.plus_viveza(),
        s.plus_tearing()
    );
}

/// El stream terminó (Quit, X o vuelta al inicio). Idempotente.
pub fn al_terminar() {
    if !ACTIVA.swap(false, Ordering::SeqCst) {
        return;
    }
    REACCIONES.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(g) = GRABACION.get() {
        g.sesion_terminada();
    }
    if let Some(p) = PRESENCIA.get() {
        p.sesion_terminada();
    }
}

/// Cierre de la app: deja OBS como estaba antes de que lo tocáramos.
pub fn al_salir() {
    al_terminar();
    if let Some(g) = GRABACION.get() {
        g.salir(Duration::from_secs(6));
    }
}

/// F9 durante el stream.
pub fn guardar_clip() {
    GRABACION.get_or_init(Grabacion::nueva).guardar_clip();
}

/// Avisos pendientes de los hilos, como toasts.
pub fn toasts() -> Vec<ToastData> {
    let Some(g) = GRABACION.get() else {
        return Vec::new();
    };
    g.avisos()
        .into_iter()
        .map(|a| {
            let mut t = ToastData::new(
                if a.error {
                    ToastKind::Warn
                } else {
                    ToastKind::Success
                },
                a.texto,
            );
            t.timeout = Duration::from_secs(if a.error { 6 } else { 3 });
            t
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resuelve_la_consola_pedida() {
        let dir = std::env::temp_dir().join(format!("chiaki-plus-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let s = chiaki_settings::Settings::open_at(chiaki_settings::settings::SettingsPaths {
            settings: dir.join("settings.ini"),
            default_settings: dir.join("settings.ini"),
            placebo: dir.join("placebo.ini"),
            base: dir.clone(),
        })
        .unwrap();
        assert!(matches!(
            resolver(" 192.168.1.50 ", &s),
            Some(crate::backend::HostId::Address { host }) if host == "192.168.1.50"
        ));
        assert!(resolver("PS5-123", &s).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn describe_el_modo() {
        assert_eq!(
            modo(1080, 60, 100_000, false),
            "Remote Play · 1080p60 · 100 Mbps"
        );
        assert_eq!(
            modo(720, 30, 15_500, true),
            "Remote Play por internet · 720p30 · 16 Mbps"
        );
    }
}
