// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Grabación continua con OBS mientras hay stream, búfer de clips (F9 = últimos 30 s) y
//! versión vertical automática. Todo en un hilo propio: la interfaz solo manda órdenes y
//! recoge avisos para sus toasts.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::obs::{self, Atajo, Escena, Perfil, ESCENA_CHIAKI};
use crate::vertical::{self, Audio, Encuadre};

/// Qué hacer en esta sesión (se lee de los ajustes al conectar).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    pub grabar_siempre: bool,
    pub clips: bool,
    pub vertical: bool,
    pub encuadre: Encuadre,
    pub audio: Audio,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            grabar_siempre: true,
            clips: true,
            vertical: true,
            encuadre: Encuadre::Completo,
            audio: Audio::JuegoMicro,
        }
    }
}

/// Aviso para la interfaz.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aviso {
    pub texto: String,
    pub error: bool,
}

enum Orden {
    Inicio(Config),
    Fin,
    Clip,
    /// Cierre de la app: parar ya lo nuestro y avisar al terminar.
    Salir(Sender<()>),
}

/// Tras un corte, cuánto esperar antes de parar la grabación (por si reconecta).
const GRACIA: Duration = Duration::from_secs(8);
const ESPERA_CLIP: Duration = Duration::from_secs(15);

pub struct Grabacion {
    tx: Sender<Orden>,
    avisos: Mutex<Receiver<Aviso>>,
}

/// Ruta del último clip escrito según el registro de OBS
/// (`Wrote replay buffer to 'D:/…/Clip AV1_….mp4'`).
pub fn ultimo_clip_del_log(log: &str) -> Option<PathBuf> {
    let marca = "Wrote replay buffer to '";
    let i = log.rfind(marca)? + marca.len();
    let fin = log[i..].find('\'')?;
    Some(PathBuf::from(log[i..i + fin].replace('/', r"\")))
}

fn log_actual() -> String {
    std::fs::read_dir(obs::carpeta_obs().join("logs"))
        .ok()
        .and_then(|d| {
            d.flatten()
                .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
                .max_by_key(|(t, _)| *t)
        })
        .and_then(|(_, p)| std::fs::read(p).ok())
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default()
}

struct Estado {
    escena: Escena,
    config: Config,
    perfil: Option<Perfil>,
    obs_mio: bool,
    grabacion_mia: bool,
    bufer_mio: bool,
    parar_en: Option<Instant>,
    /// Clip pedido: momento y último clip conocido antes de pedirlo.
    clip: Option<(Instant, Option<PathBuf>)>,
    avisar: Sender<Aviso>,
}

impl Estado {
    fn avisar(&self, texto: impl Into<String>, error: bool) {
        let texto = texto.into();
        if error {
            tracing::warn!("plus: {texto}");
        } else {
            tracing::info!("plus: {texto}");
        }
        let _ = self.avisar.send(Aviso { texto, error });
    }

    fn atajo(&self, f: impl Fn(&Perfil) -> Option<Atajo>) -> Option<Atajo> {
        self.perfil.as_ref().and_then(f)
    }

    fn asegurar(&mut self) {
        let c = self.config;
        if !c.grabar_siempre && !c.clips {
            return;
        }
        if obs::exe().is_none() {
            self.avisar("OBS no está instalado: la partida no se graba", true);
            return;
        }
        self.perfil = obs::perfil();
        if !obs::corriendo() {
            if !obs::escena_instalada(&self.escena) {
                match obs::instalar(&self.escena) {
                    Ok(r) => tracing::info!(
                        "plus: escena «{}» añadida a OBS (respaldo {:?})",
                        self.escena.nombre,
                        r
                    ),
                    Err(e) => tracing::warn!("plus: no se pudo añadir la escena a OBS: {e}"),
                }
            }
            match obs::abrir(&self.escena, c.grabar_siempre, c.clips) {
                Ok(()) => {
                    self.obs_mio = true;
                    self.grabacion_mia = c.grabar_siempre;
                    self.bufer_mio = c.clips;
                    let s = self
                        .perfil
                        .as_ref()
                        .and_then(|p| p.segundos_bufer)
                        .unwrap_or(30);
                    self.avisar(
                        match (c.grabar_siempre, c.clips) {
                            (true, true) => {
                                format!("Grabando la partida · F9 guarda los últimos {s} s")
                            }
                            (true, false) => "Grabando la partida".to_owned(),
                            _ => format!("Clips listos: F9 guarda los últimos {s} s"),
                        },
                        false,
                    );
                }
                Err(e) => self.avisar(e, true),
            }
            return;
        }
        // OBS ya estaba abierto: encender lo que falte y cambiar a la escena.
        let s = obs::salidas();
        if c.grabar_siempre && !s.grabando {
            if let Some(a) = self.atajo(|p| p.iniciar_grabacion) {
                obs::pulsar(a);
                self.grabacion_mia = true;
            }
        }
        if c.clips && !s.bufer {
            if let Some(a) = self.atajo(|p| p.iniciar_bufer) {
                obs::pulsar(a);
                self.bufer_mio = true;
            }
        }
        if let Some(vk) = obs::vk_de_obs(self.escena.tecla) {
            obs::pulsar(Atajo {
                vk,
                ctrl: true,
                shift: false,
                alt: true,
            });
        }
        self.avisar("OBS: grabando la partida en la escena de chiaki", false);
    }

    fn parar(&mut self) {
        let s = obs::salidas();
        if self.grabacion_mia && s.grabando {
            if let Some(a) = self.atajo(|p| p.detener_grabacion) {
                obs::pulsar(a);
            }
        }
        if self.bufer_mio && s.bufer {
            if let Some(a) = self.atajo(|p| p.detener_bufer) {
                obs::pulsar(a);
            }
        }
        if self.obs_mio {
            std::thread::sleep(Duration::from_secs(2));
            let s = obs::salidas();
            if s.grabando || s.bufer || s.ajenas() {
                tracing::info!("plus: OBS sigue abierto (tiene salidas activas): {s:?}");
            } else {
                obs::cerrar();
                tracing::info!("plus: OBS cerrado");
            }
        }
        if self.grabacion_mia {
            if let Some(c) = self.perfil.as_ref().and_then(|p| p.carpeta.clone()) {
                tracing::info!("plus: grabación de la partida en {}", c.display());
            }
        }
        self.obs_mio = false;
        self.grabacion_mia = false;
        self.bufer_mio = false;
    }

    fn pedir_clip(&mut self) {
        if !obs::corriendo() {
            self.avisar("Clips: OBS no está abierto", true);
            return;
        }
        if self.perfil.is_none() {
            self.perfil = obs::perfil();
        }
        if !obs::salidas().bufer {
            self.avisar("Clips: el búfer de OBS está apagado (Ctrl+Shift+F10)", true);
            return;
        }
        let Some(a) = self.atajo(|p| p.guardar_clip) else {
            self.avisar("Clips: OBS no tiene atajo para guardar el búfer", true);
            return;
        };
        obs::pulsar(a);
        self.clip = Some((Instant::now(), ultimo_clip_del_log(&log_actual())));
        self.avisar("Guardando clip…", false);
    }

    fn revisar_clip(&mut self) {
        let Some((desde, previo)) = self.clip.clone() else {
            return;
        };
        let nuevo = ultimo_clip_del_log(&log_actual()).filter(|p| Some(p) != previo.as_ref());
        if let Some(p) = nuevo {
            self.clip = None;
            let nombre = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if self.config.vertical {
                self.avisar(
                    format!("Clip guardado: {nombre} · preparando versión TikTok"),
                    false,
                );
                let (tx, enc, aud) = (self.avisar.clone(), self.config.encuadre, self.config.audio);
                std::thread::spawn(move || {
                    // OBS termina de cerrar el archivo justo después de anunciarlo.
                    std::thread::sleep(Duration::from_secs(2));
                    let aviso = match vertical::convertir(&p, enc, aud, true) {
                        Ok(s) => {
                            tracing::info!("plus: vertical lista {}", s.display());
                            Aviso {
                                texto: format!("Versión TikTok lista en {}", vertical::CARPETA),
                                error: false,
                            }
                        }
                        Err(e) => {
                            tracing::warn!("plus: vertical falló: {e}");
                            Aviso {
                                texto: "No se pudo crear la versión TikTok (detalle en el log)"
                                    .into(),
                                error: true,
                            }
                        }
                    };
                    let _ = tx.send(aviso);
                });
            } else {
                self.avisar(format!("Clip guardado: {nombre}"), false);
            }
        } else if desde.elapsed() >= ESPERA_CLIP {
            self.clip = None;
            self.avisar("OBS no guardó el clip en 15 s", true);
        }
    }
}

impl Grabacion {
    pub fn nueva() -> Grabacion {
        Self::con_escena(ESCENA_CHIAKI)
    }

    pub fn con_escena(escena: Escena) -> Grabacion {
        let (tx, rx) = channel::<Orden>();
        let (avisar, avisos) = channel::<Aviso>();
        let _ = std::thread::Builder::new()
            .name("plus-grabacion".into())
            .spawn(move || {
                let mut e = Estado {
                    escena,
                    config: Config::default(),
                    perfil: None,
                    obs_mio: false,
                    grabacion_mia: false,
                    bufer_mio: false,
                    parar_en: None,
                    clip: None,
                    avisar,
                };
                loop {
                    match rx.recv_timeout(Duration::from_millis(400)) {
                        Ok(Orden::Inicio(c)) => {
                            e.config = c;
                            if e.parar_en.take().is_none()
                                || !(e.obs_mio || e.grabacion_mia || e.bufer_mio)
                            {
                                e.asegurar();
                            }
                        }
                        Ok(Orden::Fin) => {
                            if e.obs_mio || e.grabacion_mia || e.bufer_mio {
                                e.parar_en = Some(Instant::now() + GRACIA);
                            }
                        }
                        Ok(Orden::Clip) => e.pedir_clip(),
                        Ok(Orden::Salir(listo)) => {
                            if e.obs_mio || e.grabacion_mia || e.bufer_mio {
                                e.parar();
                            }
                            let _ = listo.send(());
                            break;
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => {
                            e.parar();
                            break;
                        }
                    }
                    if e.parar_en.is_some_and(|t| Instant::now() >= t) {
                        e.parar_en = None;
                        e.parar();
                    }
                    e.revisar_clip();
                }
            });
        Grabacion {
            tx,
            avisos: Mutex::new(avisos),
        }
    }

    pub fn sesion_iniciada(&self, c: Config) {
        let _ = self.tx.send(Orden::Inicio(c));
    }

    pub fn sesion_terminada(&self) {
        let _ = self.tx.send(Orden::Fin);
    }

    pub fn guardar_clip(&self) {
        let _ = self.tx.send(Orden::Clip);
    }

    /// Al cerrar la app: detiene la grabación/búfer que abrimos y cierra OBS si lo abrimos
    /// nosotros. Espera como mucho `max`.
    pub fn salir(&self, max: Duration) {
        let (tx, rx) = channel();
        if self.tx.send(Orden::Salir(tx)).is_ok() {
            let _ = rx.recv_timeout(max);
        }
    }

    /// Avisos pendientes para mostrar.
    pub fn avisos(&self) -> Vec<Aviso> {
        self.avisos
            .lock()
            .map(|r| r.try_iter().collect())
            .unwrap_or_default()
    }
}

/// Configuración desde los ajustes de chiaki.
/// Momentos automáticos (clip al reaccionar fuerte al micrófono), si están activados junto
/// con los clips. Devuelve la escucha en marcha; al soltarla se detiene.
pub fn reacciones_de(
    s: &chiaki_settings::Settings,
    g: &'static Grabacion,
) -> Option<crate::reacciones::Reacciones> {
    if !(s.plus_reacciones() && s.plus_clips()) {
        return None;
    }
    let margen = s.plus_reacciones_margen().clamp(8.0, 40.0) as f32;
    match crate::reacciones::Reacciones::iniciar(margen, move || g.guardar_clip()) {
        Ok(r) => {
            tracing::info!("plus: momentos automáticos activos (margen {margen:.0} dB)");
            Some(r)
        }
        Err(e) => {
            tracing::warn!("plus: momentos automáticos: {e}");
            None
        }
    }
}

pub fn config_de(s: &chiaki_settings::Settings) -> Config {
    Config {
        grabar_siempre: s.plus_grabar_siempre(),
        clips: s.plus_clips(),
        vertical: s.plus_vertical(),
        encuadre: Encuadre::desde(&s.plus_vertical_encuadre()).unwrap_or(Encuadre::Completo),
        audio: Audio::desde(&s.plus_vertical_audio()).unwrap_or(Audio::JuegoMicro),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encuentra_el_ultimo_clip_en_el_registro() {
        let log = "19:49:48.113: [ffmpeg muxer: 'Replay Buffer'] Wrote replay buffer to 'D:/Videos/OBS/Grabaciones/Clip AV1_1.mp4'\n\
                   20:10:06.000: [ffmpeg muxer: 'Replay Buffer'] Wrote replay buffer to 'D:/Videos/OBS/Grabaciones/Clip AV1_2.mp4'\n";
        assert_eq!(
            ultimo_clip_del_log(log),
            Some(PathBuf::from(r"D:\Videos\OBS\Grabaciones\Clip AV1_2.mp4"))
        );
        assert_eq!(ultimo_clip_del_log("nada"), None);
    }

    #[test]
    fn configuracion_por_defecto() {
        let c = Config::default();
        assert!(c.grabar_siempre && c.clips && c.vertical);
        assert_eq!(c.audio, Audio::JuegoMicro);
    }
}
