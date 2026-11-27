//! Extra: ¿hay una capturadora HDMI conectada? (para la fila de Inicio y Big Picture).
//!
//! Preguntarle a Media Foundation puede tardar, así que se pregunta en segundo plano cada
//! [`VIGENCIA`] mientras alguna pantalla lo pide, y la interfaz solo lee lo último que se supo.
//! Cuando cambia (se conectó o se desconectó), se redibuja.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use gpui::{AsyncApp, Context, WeakEntity};

use crate::app::AppShell;

/// Cada cuánto se vuelve a mirar.
const VIGENCIA: Duration = Duration::from_secs(10);

struct Estado {
    /// Nombre de la capturadora conectada.
    nombre: Option<String>,
    mirado: Option<Instant>,
    buscando: bool,
}

static ESTADO: Mutex<Estado> = Mutex::new(Estado {
    nombre: None,
    mirado: None,
    buscando: false,
});

/// La capturadora conectada (su nombre), según lo último que se supo. Si hace rato que no se
/// mira, vuelve a mirar en segundo plano.
pub(crate) fn conectada(cx: &mut Context<AppShell>) -> Option<String> {
    let mut e = ESTADO.lock().unwrap_or_else(|p| p.into_inner());
    if !e.buscando && e.mirado.is_none_or(|t| t.elapsed() > VIGENCIA) {
        e.buscando = true;
        cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
            let nombre = cx.background_executor().spawn(async { buscar() }).await;
            let cambio = {
                let mut e = ESTADO.lock().unwrap_or_else(|p| p.into_inner());
                e.buscando = false;
                e.mirado = Some(Instant::now());
                let cambio = e.nombre != nombre;
                if cambio {
                    tracing::info!(
                        "capture card: {}",
                        if nombre.is_some() {
                            "connected"
                        } else {
                            "not connected"
                        }
                    );
                }
                e.nombre = nombre;
                cambio
            };
            if cambio {
                let _ = this.update(cx, |_, cx| cx.notify());
            }
        })
        .detach();
    }
    e.nombre.clone()
}

#[cfg(windows)]
fn buscar() -> Option<String> {
    chiaki_captura::video::con_media_foundation(|| {
        Ok(chiaki_captura::dispositivo::capturadora(None)?.map(|c| c.nombre))
    })
    .unwrap_or_else(|e| {
        tracing::debug!("capture card: could not list devices: {e}");
        None
    })
}

/// Linux: el visor de la capturadora todavía es solo de Windows.
#[cfg(not(windows))]
fn buscar() -> Option<String> {
    None
}
