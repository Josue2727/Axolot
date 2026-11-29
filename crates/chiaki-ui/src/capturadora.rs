//! Extra: las capturadoras HDMI conectadas (para Inicio, «Agregar consola» y Big Picture).
//!
//! Preguntarle a Media Foundation (o a V4L2, en Linux) puede tardar, así que se pregunta en
//! segundo plano cada [`VIGENCIA`] mientras alguna pantalla lo pide, y la interfaz solo lee lo
//! último que se supo. Cuando cambia (se conectó o se desconectó una), se redibuja. Con más de
//! una, la elegida en «Agregar consola» (`plus/captura_dispositivo`) es la que se usa.
//!
//! Extra: también se recuerda qué consola hay detrás de cada una ([`Fuente`], en
//! `plus/captura_consolas`, ver [`chiaki_settings::captura`]): se muestra con su nombre en
//! Inicio y en Consolas, y el visor da los consejos que le tocan. Lo guardado antes de esto no
//! tiene esa clave: la consola no se sabe y todo sigue como antes.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chiaki_i18n::t;
use gpui::{AsyncApp, Context, WeakEntity};

use crate::app::AppShell;
use crate::components::{ToastData, ToastKind};
pub use chiaki_settings::captura::{con_fuente, fuente_de, Fuente};

/// Cada cuánto se vuelve a mirar.
const VIGENCIA: Duration = Duration::from_secs(10);

struct Estado {
    /// Los nombres de las capturadoras conectadas.
    todas: Vec<String>,
    mirado: Option<Instant>,
    buscando: bool,
}

static ESTADO: Mutex<Estado> = Mutex::new(Estado {
    todas: Vec::new(),
    mirado: None,
    buscando: false,
});

/// Las capturadoras conectadas, según lo último que se supo. Si hace rato que no se mira,
/// vuelve a mirar en segundo plano.
pub(crate) fn todas(cx: &mut Context<AppShell>) -> Vec<String> {
    let mut e = ESTADO.lock().unwrap_or_else(|p| p.into_inner());
    if !e.buscando && e.mirado.is_none_or(|t| t.elapsed() > VIGENCIA) {
        e.buscando = true;
        cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
            let todas = cx.background_executor().spawn(async { buscar() }).await;
            let cambio = {
                let mut e = ESTADO.lock().unwrap_or_else(|p| p.into_inner());
                e.buscando = false;
                e.mirado = Some(Instant::now());
                let cambio = e.todas != todas;
                if cambio {
                    tracing::info!("capture cards connected: {}", todas.len());
                }
                e.todas = todas;
                cambio
            };
            if cambio {
                let _ = this.update(cx, |_, cx| cx.notify());
            }
        })
        .detach();
    }
    e.todas.clone()
}

/// La capturadora que se usa: la preferida si está conectada; si no, la primera.
pub(crate) fn conectada(preferida: &str, cx: &mut Context<AppShell>) -> Option<String> {
    elegir(&todas(cx), preferida)
}

/// La preferida (si está entre las conectadas) o la primera.
pub fn elegir(todas: &[String], preferida: &str) -> Option<String> {
    let preferida = preferida.trim();
    todas
        .iter()
        .find(|n| !preferida.is_empty() && n.eq_ignore_ascii_case(preferida))
        .or_else(|| todas.first())
        .cloned()
}

/// Guarda cuál usar (la elegida en «Agregar consola»).
pub(crate) fn preferir(
    settings: &Arc<Mutex<chiaki_settings::Settings>>,
    nombre: &str,
    cx: &mut Context<AppShell>,
) {
    let r = settings
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .update(|s| s.set_plus_captura_dispositivo(nombre.to_owned()));
    if let Err(e) = r {
        tracing::warn!("capture card: could not save the chosen device: {e}");
    }
    cx.notify();
}

/// Extra: como [`preferir`], y además qué consola llega por ella.
pub(crate) fn preferir_con_fuente(
    settings: &Arc<Mutex<chiaki_settings::Settings>>,
    nombre: &str,
    fuente: Fuente,
    cx: &mut Context<AppShell>,
) {
    let r = settings
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .update(|s| {
            s.set_plus_captura_dispositivo(nombre.to_owned());
            let lista = con_fuente(&s.plus_captura_consolas(), nombre, fuente);
            s.set_plus_captura_consolas(lista);
        });
    match r {
        Ok(()) => tracing::info!("capture card: chosen, source {fuente:?}"),
        Err(e) => tracing::warn!("capture card: could not save the chosen device: {e}"),
    }
    cx.notify();
}

/// Abre el visor con la capturadora elegida (`--dispositivo`), o con la que encuentre.
pub(crate) fn abrir(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    let preferida = shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .plus_captura_dispositivo();
    let conectadas = todas(cx);
    let Some(nombre) = conectadas
        .iter()
        .find(|n| !preferida.trim().is_empty() && n.eq_ignore_ascii_case(preferida.trim()))
        .cloned()
    else {
        crate::pages::settings::extras::abrir_capturadora(shell, cx);
        return;
    };
    let r = std::env::current_exe().and_then(|exe| {
        std::process::Command::new(exe)
            .arg("--capturadora")
            .arg("--dispositivo")
            .arg(nombre)
            .spawn()
    });
    let aviso = match r {
        Ok(_) => ToastData::new(ToastKind::Info, t!("settings.extras.capture_opening")),
        Err(e) => {
            tracing::warn!("capture card: could not open the viewer: {e}");
            ToastData::new(ToastKind::Danger, t!("settings.extras.capture_open_failed"))
                .message(e.to_string())
        }
    };
    shell.push_toast(aviso, cx);
}

#[cfg(windows)]
fn buscar() -> Vec<String> {
    chiaki_captura::video::con_media_foundation(|| {
        Ok(chiaki_captura::dispositivo::camaras()?
            .into_iter()
            .filter(|c| chiaki_captura::dispositivo::es_capturadora(&c.nombre, &c.enlace))
            .map(|c| c.nombre)
            .collect::<Vec<_>>())
    })
    .unwrap_or_else(|e| {
        tracing::debug!("capture card: could not list devices: {e}");
        Vec::new()
    })
}

/// Linux: las de V4L2 que no parecen una cámara web (como el visor de Linux al elegir una).
#[cfg(target_os = "linux")]
fn buscar() -> Vec<String> {
    use chiaki_captura::linux::v4l2;
    v4l2::camaras()
        .into_iter()
        .filter(|c| v4l2::es_capturadora(&c.nombre))
        .map(|c| c.nombre)
        .collect()
}

/// Otros sistemas: no hay visor de capturadora.
#[cfg(not(any(windows, target_os = "linux")))]
fn buscar() -> Vec<String> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_usa_la_preferida_si_esta_conectada() {
        let todas = vec!["USB Video".to_owned(), "Otra".to_owned()];
        assert_eq!(elegir(&todas, "otra").as_deref(), Some("Otra"));
        assert_eq!(elegir(&todas, "").as_deref(), Some("USB Video"));
        // La preferida no está: la primera.
        assert_eq!(elegir(&todas, "Vieja").as_deref(), Some("USB Video"));
        assert_eq!(elegir(&[], "Otra"), None);
    }
}
