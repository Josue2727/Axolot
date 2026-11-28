//! Extra: lo nuevo de Inicio.
//!
//! - La última sesión (para «Al abrir → última consola»; Recientes está en `crate::recientes`).
//! - «Encender y jugar»: despertar la consola y conectar cuando esté lista.
//! - Al abrir Axolot: quedarse en Inicio, abrir la capturadora o conectar a la última consola.
//! - Despertar la consola al abrir.
//! - El acceso a la carpeta de clips.
//!
//! Todo se puede apagar en Ajustes → Extras → Inicio.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use chiaki_i18n::t;
use gpui::Context;

use crate::app::AppShell;
use crate::components::{StatusKind, ToastData, ToastKind};
use crate::pages::home::{connect_entry, console_entries, wake_entry, ConsoleEntry};

/// Cuánto se espera a que la consola aparezca en la red al abrir Axolot.
const ESPERA_AL_ABRIR: Duration = Duration::from_secs(20);

/// Identificador estable de una consola: su MAC, el DUID de PSN o la dirección.
pub(crate) fn id_de(e: &ConsoleEntry) -> String {
    if let Some(mac) = e.mac {
        return mac.iter().map(|b| format!("{b:02x}")).collect();
    }
    if let Some(duid) = &e.duid {
        return format!("psn:{duid}");
    }
    e.addr.clone()
}

fn ahora_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Guarda la consola a la que te estás conectando como la última sesión.
pub(crate) fn recordar_sesion(shell: &AppShell, e: &ConsoleEntry) {
    let id = id_de(e);
    if id.is_empty() {
        return;
    }
    let nombre = e.name.clone();
    let r = shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .update(|s| {
            s.set_plus_ultima_id(id);
            s.set_plus_ultima_nombre(nombre);
            s.set_plus_ultima_hora(ahora_unix());
        });
    if let Err(err) = r {
        tracing::warn!("startup: could not save the last session: {err}");
    }
    // Extra: también para «Recientes» de la barra lateral.
    let clase = if e.ps5 { crate::recientes::Clase::Ps5 } else { crate::recientes::Clase::Ps4 };
    crate::recientes::recordar(shell.backend.settings(), &id_de(e), &e.name, clase);
}

/// Cuánto se espera a que una consola despertada desde Inicio quede lista para jugar.
const ESPERA_ENCENDER: Duration = Duration::from_secs(90);

/// Extra: «Encender y jugar» de la portada: despierta la consola y, cuando aparece lista en la
/// red, se conecta sola (como «Al abrir → última consola»).
pub(crate) fn encender_y_jugar(shell: &mut AppShell, e: &ConsoleEntry, cx: &mut Context<AppShell>) {
    wake_entry(shell, e, cx);
    let id = id_de(e);
    if id.is_empty() || e.registered.is_none() {
        return;
    }
    tracing::info!("home: waking up the console, connecting when it is ready");
    *PENDIENTE.lock().unwrap_or_else(|p| p.into_inner()) = Some(AlAbrir {
        hasta: Instant::now() + ESPERA_ENCENDER,
        despertar: false,
        conectar: true,
        esperar_lista: true,
        id,
    });
}

/// «hace 5 min», «hace 2 h», «ayer», «hace 3 días».
pub(crate) fn hace(segundos: i64) -> String {
    let s = segundos.max(0);
    match s {
        0..=59 => t!("home.ago_now").to_owned(),
        60..=3599 => t!("home.ago_minutes", n = s / 60),
        3600..=86_399 => t!("home.ago_hours", n = s / 3600),
        86_400..=172_799 => t!("home.ago_yesterday").to_owned(),
        _ => t!("home.ago_days", n = s / 86_400),
    }
}

/// Abre la carpeta de clips: la elegida en Ajustes, la del perfil de OBS o la de Videos.
pub(crate) fn abrir_clips(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    let elegida = shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .plus_clips_carpeta();
    // Extra: la misma carpeta que lista la sección Clips (también en Linux).
    let carpeta = crate::clips_recientes::carpeta(&elegida);
    if let Err(e) = chiaki_plus::grabacion::abrir_carpeta(&carpeta) {
        shell.push_toast(
            ToastData::new(ToastKind::Danger, t!("home.qa_clips"))
                .message(t!("home.clips_open_failed", error = e)),
            cx,
        );
    }
}

/// Lo pendiente al abrir: despertar y/o conectar a la última consola.
struct AlAbrir {
    hasta: Instant,
    despertar: bool,
    conectar: bool,
    /// Extra: no conectar mientras siga en reposo (ya se despertó; ver `encender_y_jugar`).
    esperar_lista: bool,
    id: String,
}

static EMPEZADO: AtomicBool = AtomicBool::new(false);
static PENDIENTE: Mutex<Option<AlAbrir>> = Mutex::new(None);

/// Se llama cada 100 ms desde el bucle de eventos. La primera vez lee «Al abrir Axolot» y
/// «Despertar al abrir»; después espera (como mucho [`ESPERA_AL_ABRIR`]) a que la consola
/// aparezca en la red para despertarla o conectarse.
pub(crate) fn al_abrir(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    // Con la bienvenida abierta se espera a que termine (puede cambiar estos ajustes).
    if shell.bienvenida.is_some() {
        return;
    }
    if !EMPEZADO.swap(true, Ordering::SeqCst) {
        let (modo, despertar, id) = {
            let s = shell
                .backend
                .settings()
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            (
                s.plus_al_abrir(),
                s.plus_despertar_al_abrir(),
                s.plus_ultima_id(),
            )
        };
        if modo == "capturadora" {
            tracing::info!("startup: on open → capture card");
            crate::pages::settings::extras::abrir_capturadora(shell, cx);
        }
        let conectar = modo == "ultima" && !id.is_empty();
        if despertar || conectar {
            tracing::info!("startup: on open → wake={despertar} connect={conectar}");
            *PENDIENTE.lock().unwrap_or_else(|p| p.into_inner()) = Some(AlAbrir {
                hasta: Instant::now() + ESPERA_AL_ABRIR,
                despertar,
                conectar,
                esperar_lista: false,
                id,
            });
        }
        return;
    }

    enum Hacer {
        Conectar(ConsoleEntry),
        Despertar(ConsoleEntry),
    }
    let hacer = {
        let mut guarda = PENDIENTE.lock().unwrap_or_else(|p| p.into_inner());
        let Some(p) = guarda.as_mut() else {
            return;
        };
        if Instant::now() > p.hasta {
            tracing::info!("startup: the console did not show up on the network in time");
            *guarda = None;
            return;
        }
        let entradas = console_entries(shell);
        // La última consola, o (solo para despertar) la primera registrada en la red.
        let objetivo = if p.id.is_empty() {
            entradas
                .iter()
                .find(|e| e.registered.is_some() && !e.psn)
                .cloned()
        } else {
            entradas.iter().find(|e| id_de(e) == p.id).cloned()
        };
        let Some(e) = objetivo else {
            return;
        };
        let estado = e.status;
        // (qué hacer, ya no queda nada pendiente)
        let (hacer, listo) = match estado {
            StatusKind::Offline | StatusKind::Unregistered => (None, false),
            // Extra: ya se despertó; se espera a que esté lista.
            StatusKind::Standby if p.esperar_lista => (None, false),
            // Conectar también la despierta.
            _ if p.conectar => (Some(Hacer::Conectar(e)), true),
            StatusKind::Standby if p.despertar => (Some(Hacer::Despertar(e)), true),
            // Ya está encendida: no hay nada que despertar.
            StatusKind::Ready => (None, true),
            _ => (None, false),
        };
        if listo {
            *guarda = None;
        }
        hacer
    };
    match hacer {
        Some(Hacer::Conectar(e)) => connect_entry(shell, &e, cx),
        Some(Hacer::Despertar(e)) => wake_entry(shell, &e, cx),
        None => {}
    }
}

#[cfg(test)]
mod pruebas {
    use super::hace;
    use chiaki_i18n::t;

    #[test]
    fn dice_hace_cuanto_fue() {
        assert_eq!(hace(5), t!("home.ago_now"));
        assert_eq!(hace(-10), t!("home.ago_now"));
        assert_eq!(hace(5 * 60), t!("home.ago_minutes", n = 5));
        assert_eq!(hace(2 * 3600 + 10), t!("home.ago_hours", n = 2));
        assert_eq!(hace(30 * 3600), t!("home.ago_yesterday"));
        assert_eq!(hace(4 * 86_400), t!("home.ago_days", n = 4));
    }
}
