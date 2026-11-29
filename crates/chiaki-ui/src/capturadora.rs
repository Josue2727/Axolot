//! Extra: las capturadoras HDMI conectadas (para Inicio, «Agregar consola» y Big Picture).
//!
//! Preguntarle a Media Foundation (o a V4L2, en Linux) puede tardar, así que se pregunta en
//! segundo plano cada [`VIGENCIA`] mientras alguna pantalla lo pide, y la interfaz solo lee lo
//! último que se supo. Cuando cambia (se conectó o se desconectó una), se redibuja. Con más de
//! una, la elegida en «Agregar consola» (`plus/captura_dispositivo`) es la que se usa.
//!
//! Extra: también se recuerda qué hay detrás de cada una ([`Fuente`], en
//! `plus/captura_consolas`): una PS3 por componentes o AV se muestra como «PS3» en Inicio. Lo
//! guardado antes de esto no tiene esa clave y se lee como siempre: capturadora HDMI.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chiaki_i18n::t;
use gpui::{AsyncApp, Context, WeakEntity};

use crate::app::AppShell;
use crate::components::{ToastData, ToastKind};
use crate::lista_ini;

/// Cada cuánto se vuelve a mirar.
const VIGENCIA: Duration = Duration::from_secs(10);

/// Extra: qué llega por la capturadora.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fuente {
    /// Lo de siempre: cualquier cosa por HDMI.
    #[default]
    Hdmi,
    /// Una PS3 por cable de componentes o AV (por HDMI no se puede: ver `docs/PS3.md`).
    Ps3,
}

impl Fuente {
    /// Cómo se guarda (`""` para la de siempre, que no se guarda).
    pub fn id(self) -> &'static str {
        match self {
            Fuente::Hdmi => "",
            Fuente::Ps3 => "ps3",
        }
    }

    /// Lo guardado; lo que no se entiende (de una versión más nueva, por ejemplo) es HDMI.
    pub fn de(id: &str) -> Fuente {
        match id.trim() {
            "ps3" => Fuente::Ps3,
            _ => Fuente::Hdmi,
        }
    }
}

/// La fuente de `dispositivo` según `plus/captura_consolas` (sin la clave, o sin ese
/// dispositivo en la lista, HDMI).
pub fn fuente_de(guardado: &str, dispositivo: &str) -> Fuente {
    let dispositivo = dispositivo.trim();
    lista_ini::leer(guardado)
        .into_iter()
        .find_map(|c| match c.as_slice() {
            [nombre, fuente, ..] if nombre.trim().eq_ignore_ascii_case(dispositivo) => {
                Some(Fuente::de(fuente))
            }
            _ => None,
        })
        .unwrap_or_default()
}

/// `plus/captura_consolas` con `dispositivo` como `fuente` (HDMI lo saca de la lista). Lo que
/// no se entiende se deja como estaba, por si es de una versión más nueva.
pub fn con_fuente(guardado: &str, dispositivo: &str, fuente: Fuente) -> String {
    let dispositivo = dispositivo.trim();
    let mut lista: Vec<Vec<String>> = lista_ini::leer(guardado)
        .into_iter()
        .filter(|c| {
            c.first()
                .is_none_or(|n| !n.trim().eq_ignore_ascii_case(dispositivo))
        })
        .collect();
    if fuente != Fuente::Hdmi && !dispositivo.is_empty() {
        lista.push(vec![dispositivo.to_owned(), fuente.id().to_owned()]);
    }
    lista_ini::escribir(lista)
}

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

/// Extra: como [`preferir`], y además qué llega por ella (HDMI o una PS3).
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

    /// Lo guardado antes de la PS3 (sin `plus/captura_consolas`) sigue siendo una capturadora
    /// HDMI, y lo que no se entiende también.
    #[test]
    fn sin_la_clave_es_hdmi_como_antes() {
        assert_eq!(fuente_de("", "USB3.0 Capture"), Fuente::Hdmi);
        assert_eq!(fuente_de("basura", "USB3.0 Capture"), Fuente::Hdmi);
        // De una versión más nueva: una fuente que esta no conoce.
        let futuro = lista_ini::escribir([["USB3.0 Capture", "ps2"]]);
        assert_eq!(fuente_de(&futuro, "USB3.0 Capture"), Fuente::Hdmi);
        assert_eq!(Fuente::de(""), Fuente::Hdmi);
        assert_eq!(Fuente::default(), Fuente::Hdmi);
    }

    #[test]
    fn la_ps3_queda_en_su_capturadora() {
        let g = con_fuente("", "USB3.0 Capture", Fuente::Ps3);
        assert!(!g.contains([',', ';', ' ']), "{g}");
        assert_eq!(fuente_de(&g, "usb3.0 capture"), Fuente::Ps3);
        // La otra capturadora sigue siendo HDMI.
        assert_eq!(fuente_de(&g, "Cam Link 4K"), Fuente::Hdmi);
        // Sin repetir, y HDMI la saca de la lista.
        let g = con_fuente(&g, "USB3.0 Capture", Fuente::Ps3);
        assert_eq!(lista_ini::leer(&g).len(), 1);
        let g = con_fuente(&g, "USB3.0 Capture", Fuente::Hdmi);
        assert_eq!(g, "");
        // Lo de otras capturadoras (y lo de versiones más nuevas) se respeta.
        let futuro = lista_ini::escribir([["Otra", "ps2"]]);
        let g = con_fuente(&futuro, "USB3.0 Capture", Fuente::Ps3);
        assert_eq!(fuente_de(&g, "USB3.0 Capture"), Fuente::Ps3);
        assert_eq!(lista_ini::leer(&g)[0], ["Otra", "ps2"]);
        // Sin nombre no se guarda nada.
        assert_eq!(con_fuente("", "  ", Fuente::Ps3), "");
        for f in [Fuente::Hdmi, Fuente::Ps3] {
            assert_eq!(Fuente::de(f.id()), f);
        }
    }
}
