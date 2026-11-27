// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Grabación de la partida con OBS (opcional), clips de la duración elegida (el búfer de OBS
//! guarda los últimos [`BUFER_SEGUNDOS`] en RAM y el clip se recorta, ver [`crate::recorte`]) y
//! versión vertical automática. Todo en un hilo propio: la interfaz solo manda órdenes y
//! recoge avisos para sus toasts.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use chiaki_i18n::t;

use crate::marcas::{self, Origen};
use crate::obs::{self, Accion, Escena, Perfil, Via, ESCENA_CHIAKI};
use crate::recorte;
use crate::vertical::{self, Audio, Destino, Encuadre};

/// Qué hacer en esta sesión (se lee de los ajustes al conectar).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    pub grabar_siempre: bool,
    pub clips: bool,
    pub vertical: bool,
    pub encuadre: Encuadre,
    pub audio: Audio,
    /// Subtítulos (whisper) incrustados en la versión TikTok.
    pub subtitulos: bool,
    /// Idioma de los subtítulos (`es`, `en`, `pt` o `auto`).
    pub idioma: &'static str,
    /// Resumen de la partida al terminar (si hubo 2+ momentos).
    pub resumen: bool,
    /// Buscar los mejores momentos de la partida al terminar (`--momentos --auto`).
    pub momentos: bool,
    /// Partidas de chiaki con más días van a la Papelera (0 = nunca).
    pub retencion_dias: u32,
    /// Nivel QVBR al que se recomprime la partida completa al terminar (0 = calidad original).
    /// Los clips no se tocan.
    pub partida_calidad: u32,
}

/// Idiomas admitidos para los subtítulos.
pub fn idioma_de(s: &str) -> &'static str {
    match s.trim().to_ascii_lowercase().as_str() {
        "en" => "en",
        "pt" => "pt",
        "auto" => "auto",
        _ => "es",
    }
}

impl Default for Config {
    fn default() -> Self {
        Config {
            // Solo clips: las partidas completas llenaban el disco (300 GB en un mes).
            grabar_siempre: false,
            clips: true,
            vertical: true,
            encuadre: Encuadre::POR_DEFECTO,
            audio: Audio::JuegoMicro,
            subtitulos: true,
            idioma: "es",
            resumen: true,
            momentos: false,
            retencion_dias: 0,
            partida_calidad: crate::comprimir::POR_DEFECTO,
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
    /// Clip de los últimos `u32` segundos.
    Clip(Origen, u32),
    /// Menú rápido: empezar o parar la grabación de la partida.
    AlternarGrabacion,
    /// Menú rápido: empezar o parar el directo (la plataforma se elige en OBS).
    AlternarDirecto,
    /// Cierre de la app: parar ya lo nuestro y avisar al terminar.
    Salir(Sender<()>),
}

/// Tras un corte, cuánto esperar antes de parar la grabación (por si reconecta).
const GRACIA: Duration = Duration::from_secs(8);
const ESPERA_CLIP: Duration = Duration::from_secs(15);
/// Tasa aproximada del perfil «Grabacion AV1» (para estimar minutos de disco).
const MBPS_GRABACION: f64 = 28.0;
/// Lo que guarda el búfer de repetición de OBS (en RAM, no en disco): el clip más largo.
pub const BUFER_SEGUNDOS: u32 = 300;
/// Memoria del búfer: 5 min a ~28 Mbps son ~1 GB; el resto es margen para escenas movidas.
const BUFER_MB: u32 = 2048;
/// Clips de F9 en el stream y automáticos (reacciones): como antes.
pub const CLIP_POR_DEFECTO: u32 = 30;
/// Lo que ofrece el visor de la capturadora al pulsar F9.
pub const DURACIONES: [u32; 5] = [15, 30, 60, 120, 300];

/// Directo en marcha, para la interfaz.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnDirecto {
    /// «Twitch», «YouTube - RTMPS», «Kick»… (lo puesto en OBS › Ajustes › Emisión).
    pub plataforma: Option<String>,
    pub duracion: Duration,
    pub reconectando: bool,
}

impl EnDirecto {
    /// «En directo · 12:34» o «Reconectando…».
    pub fn texto(&self) -> String {
        if self.reconectando {
            t!("plus.recording.reconnecting").to_owned()
        } else {
            t!("plus.recording.live_time", time = reloj(self.duracion))
        }
    }
}

/// «12:34» o «1:02:03».
pub fn reloj(d: Duration) -> String {
    let s = d.as_secs();
    match (s / 3600, s / 60 % 60, s % 60) {
        (0, m, s) => format!("{m}:{s:02}"),
        (h, m, s) => format!("{h}:{m:02}:{s:02}"),
    }
}

/// Aviso de directo que pierde fotogramas: más del 5 % en el último tramo, como mucho uno
/// cada [`AVISO_PERDIDOS`].
pub fn pierde_fotogramas(saltados: u64, total: u64) -> bool {
    total >= 60 && saltados * 20 > total
}
const AVISO_PERDIDOS: Duration = Duration::from_secs(300);
/// Lo que se espera a que obs-websocket conteste tras abrir OBS.
const ESPERA_OBS: Duration = Duration::from_secs(20);

pub struct Grabacion {
    tx: Sender<Orden>,
    directo: Arc<Mutex<Option<EnDirecto>>>,
    avisos: Mutex<Receiver<Aviso>>,
    /// 0 = aún no se sabe, 1 = sin grabar, 2 = grabando (lo refresca el hilo).
    grabando: Arc<AtomicU8>,
    /// Segundos Unix del inicio de la grabación de chiaki (0 = ninguna).
    desde: Arc<AtomicU64>,
    /// Carpeta de grabación del perfil de OBS (leída al empezar).
    carpeta: Option<PathBuf>,
}

/// Cada cuánto el hilo mira en el registro de OBS si está grabando.
const REFRESCO_ESTADO: Duration = Duration::from_secs(3);

/// Ruta del último clip escrito según el registro de OBS
/// (`Wrote replay buffer to 'D:/…/Clip AV1_….mp4'`).
pub fn ultimo_clip_del_log(log: &str) -> Option<PathBuf> {
    let marca = "Wrote replay buffer to '";
    let i = log.rfind(marca)? + marca.len();
    let fin = log[i..].find('\'')?;
    Some(PathBuf::from(log[i..i + fin].replace('/', r"\")))
}

fn log_actual() -> String {
    obs::registro()
}

struct Estado {
    escena: Escena,
    config: Config,
    perfil: Option<Perfil>,
    obs_mio: bool,
    grabacion_mia: bool,
    bufer_mio: bool,
    parar_en: Option<Instant>,
    grabando: Arc<AtomicU8>,
    /// Clip pedido: momento, último clip conocido antes de pedirlo, quién lo pidió y cuántos
    /// segundos quiere.
    clip: Option<(Instant, Option<PathBuf>, Origen, u32)>,
    /// El atajo del clip salió con una ventana de administrador delante (UIPI).
    clip_bloqueado: bool,
    /// Desde cuándo graba (si la grabación la empezamos nosotros).
    grabando_desde: Option<SystemTime>,
    /// Momentos de esta grabación (tiempo desde el inicio).
    marcas: Vec<(Duration, Origen)>,
    avisar: Sender<Aviso>,
    /// El directo lo empezó chiaki (se para al cerrar la app).
    directo_mio: bool,
    /// Desde cuándo transmite (si se empezó desde chiaki), por si OBS no da la duración.
    directo_desde: Option<Instant>,
    directo: Arc<Mutex<Option<EnDirecto>>>,
    plataforma: Option<String>,
    /// Fotogramas saltados y totales del directo en el último refresco.
    cuenta_directo: (u64, u64),
    aviso_perdidos: Option<Instant>,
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

    fn ordenar(&self, a: Accion) -> Via {
        obs::ordenar(a, self.perfil.as_ref())
    }

    fn asegurar(&mut self) {
        let c = self.config;
        if !c.grabar_siempre && !c.clips {
            return;
        }
        if obs::exe().is_none() {
            self.avisar(t!("plus.recording.obs_missing_no_recording"), true);
            return;
        }
        // Extra: clips de Axolot con más de N días a la Papelera.
        let dias_clips = crate::clips::Opciones::leer().retencion_dias;
        if c.clips && dias_clips > 0 {
            let tx = self.avisar.clone();
            std::thread::spawn(move || match crate::clips::limpiar_viejos(dias_clips) {
                Ok((0, _)) => {}
                Ok((n, b)) => {
                    let _ = tx.send(Aviso {
                        texto: t!(
                            "plus.recording.clips_retention_moved",
                            n = n,
                            days = dias_clips,
                            gb = format!("{:.1}", b as f64 / 1e9)
                        ),
                        error: false,
                    });
                }
                Err(e) => tracing::warn!("plus: old clips: {e}"),
            });
        }
        if c.retencion_dias > 0 {
            let (tx, dias) = (self.avisar.clone(), c.retencion_dias);
            std::thread::spawn(move || match crate::retencion::aplicar(dias) {
                Ok((0, _)) => {}
                Ok((n, b)) => {
                    let _ = tx.send(Aviso {
                        texto: t!(
                            "plus.recording.retention_moved",
                            n = n,
                            days = dias,
                            gb = format!("{:.1}", b as f64 / 1e9)
                        ),
                        error: false,
                    });
                }
                Err(e) => tracing::warn!("plus: retention: {e}"),
            });
        }
        self.perfil = obs::perfil();
        if obs::corriendo() {
            // Escenas instaladas cuando el exe era chiaki.exe.
            obs::ventana_al_dia_en_vivo(&self.escena);
        }
        if !obs::corriendo() {
            if c.clips {
                self.preparar_bufer();
            }
            self.preparar_directo();
            if !obs::escena_instalada(&self.escena) {
                match obs::instalar(&self.escena) {
                    Ok(r) => tracing::info!(
                        "plus: scene '{}' added to OBS (backup {:?})",
                        self.escena.nombre,
                        r
                    ),
                    Err(e) => tracing::warn!("plus: could not add the scene to OBS: {e}"),
                }
            }
            match obs::abrir(&self.escena, c.grabar_siempre, c.clips) {
                Ok(()) => {
                    self.obs_mio = true;
                    self.grabacion_mia = c.grabar_siempre;
                    self.empezo_grabacion();
                    self.bufer_mio = c.clips;
                    let s = recorte::duracion(self.segundos_bufer());
                    self.avisar(
                        match (c.grabar_siempre, c.clips) {
                            (true, true) => {
                                t!("plus.recording.recording_and_clips", duration = s)
                            }
                            (true, false) => t!("plus.recording.recording").to_owned(),
                            _ => t!("plus.recording.clips_ready", duration = s),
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
        if obs::es_nuestro() {
            // Lo abrió chiaki antes (p. ej. el visor se reinició): sigue siendo nuestro, y
            // al salir se para y se cierra como siempre.
            self.obs_mio = true;
            self.grabacion_mia = s.grabando;
            self.bufer_mio = s.bufer;
            if s.grabando {
                self.retomar_grabacion();
            }
            tracing::info!("plus: taking over the OBS that chiaki opened: {s:?}");
        }
        // La escena primero: la grabación empieza ya con la imagen de chiaki.
        obs::cambiar_escena(&self.escena);
        if s.grabando {
            obs::reanudar_si_en_pausa(self.perfil.as_ref());
        }
        let mut grabando = s.grabando;
        if c.grabar_siempre && !s.grabando {
            let v = self.ordenar(Accion::IniciarGrabacion);
            if v.llego() || v == Via::SinConfirmar {
                // Sin confirmar también: al salir solo se para si de verdad graba.
                self.grabacion_mia = true;
                self.empezo_grabacion();
            }
            if v.llego() {
                grabando = true;
            } else {
                self.avisar(v.explicar(t!("plus.recording.action_record_match")), true);
            }
        }
        if c.clips && !s.bufer {
            let v = self.ordenar(Accion::IniciarBufer);
            if v.llego() || v == Via::SinConfirmar {
                self.bufer_mio = true;
            }
            if !v.llego() {
                self.avisar(v.explicar(t!("plus.recording.action_start_buffer")), true);
            }
        }
        if grabando {
            self.avisar(t!("plus.recording.recording_in_scene"), false);
        }
    }

    /// Lo que guarda el búfer de OBS según su perfil.
    fn segundos_bufer(&self) -> u32 {
        self.perfil
            .as_ref()
            .and_then(|p| p.segundos_bufer)
            .unwrap_or(CLIP_POR_DEFECTO)
    }

    /// Con OBS cerrado: que el búfer guarde hasta [`BUFER_SEGUNDOS`] (OBS lo lee al abrir).
    fn preparar_bufer(&mut self) {
        match obs::asegurar_bufer(BUFER_SEGUNDOS, BUFER_MB) {
            Ok(true) => {
                tracing::info!(
                    "plus: OBS replay buffer set to {} ({BUFER_MB} MB of RAM at most)",
                    recorte::duracion(BUFER_SEGUNDOS)
                );
                self.perfil = obs::perfil();
            }
            Ok(false) => {}
            Err(e) => tracing::warn!("plus: could not enlarge the OBS replay buffer: {e}"),
        }
    }

    /// Directo por GPU si OBS lo tenía por CPU (solo con OBS cerrado).
    fn preparar_directo(&mut self) {
        match obs::asegurar_directo_por_gpu() {
            Ok(Some(c)) => {
                tracing::info!(
                    "plus: OBS streaming now uses the GPU ({c}, {} kbps) instead of x264",
                    obs::KBPS_DIRECTO
                );
                self.perfil = obs::perfil();
            }
            Ok(None) => {}
            Err(e) => tracing::warn!("plus: could not switch OBS streaming to the GPU: {e}"),
        }
    }

    /// Empieza o para el directo (abre OBS si hace falta). La plataforma y la clave se
    /// ponen en OBS › Ajustes › Emisión: chiaki no las guarda ni las lee en claro.
    fn alternar_directo(&mut self) {
        if self.perfil.is_none() {
            self.perfil = obs::perfil();
        }
        if obs::exe().is_none() {
            self.avisar(t!("plus.recording.live_needs_obs"), true);
            return;
        }
        if obs::corriendo() {
            obs::ventana_al_dia_en_vivo(&self.escena);
        } else {
            if self.config.clips {
                self.preparar_bufer();
            }
            self.preparar_directo();
            if !obs::escena_instalada(&self.escena) {
                if let Err(e) = obs::instalar(&self.escena) {
                    tracing::warn!("plus: could not add the scene to OBS: {e}");
                }
            }
            match obs::abrir(&self.escena, false, self.config.clips) {
                Ok(()) => {
                    self.obs_mio = true;
                    self.bufer_mio = self.config.clips;
                }
                Err(e) => {
                    self.avisar(e, true);
                    return;
                }
            }
        }
        let limite = Instant::now() + ESPERA_OBS;
        let plataforma = loop {
            match obs::plataforma() {
                Err(_) if Instant::now() < limite => std::thread::sleep(Duration::from_secs(1)),
                r => break r,
            }
        };
        let en_marcha = obs::directo().map_or_else(|| obs::salidas().transmitiendo, |d| d.activo);
        if en_marcha {
            let duracion = self.directo().map(|d| d.duracion);
            let v = self.ordenar(Accion::DetenerDirecto);
            if !v.llego() {
                self.avisar(v.explicar(t!("plus.recording.action_stop_live")), true);
                return;
            }
            self.terminar_directo();
            self.avisar(
                match duracion {
                    Some(d) if !d.is_zero() => {
                        t!("plus.recording.live_ended_time", time = reloj(d))
                    }
                    _ => t!("plus.recording.live_ended").to_owned(),
                },
                false,
            );
            return;
        }
        match plataforma {
            Ok(Some(p)) => {
                obs::cambiar_escena(&self.escena);
                let v = self.ordenar(Accion::IniciarDirecto);
                if !v.llego() {
                    self.avisar(v.explicar(t!("plus.recording.action_start_live")), true);
                    return;
                }
                self.directo_mio = true;
                self.directo_desde = Some(Instant::now());
                self.cuenta_directo = (0, 0);
                self.avisar(t!("plus.recording.live_on", platform = p), false);
                self.plataforma = Some(p);
            }
            Ok(None) => self.avisar(t!("plus.recording.live_no_platform"), true),
            Err(e) => self.avisar(t!("plus.recording.live_needs_websocket", error = e), true),
        }
    }

    fn directo(&self) -> Option<EnDirecto> {
        self.directo.lock().ok().and_then(|g| g.clone())
    }

    fn terminar_directo(&mut self) {
        self.directo_mio = false;
        self.directo_desde = None;
        self.plataforma = None;
        self.cuenta_directo = (0, 0);
        if let Ok(mut g) = self.directo.lock() {
            *g = None;
        }
    }

    /// Al cerrar la app: para el directo si lo empezó chiaki (sin imagen no tiene sentido).
    fn parar_directo(&mut self) {
        if self.directo_mio && obs::salidas().transmitiendo {
            let v = self.ordenar(Accion::DetenerDirecto);
            if !v.llego() {
                tracing::warn!("plus: OBS did not stop the stream ({v:?})");
            } else {
                tracing::info!("plus: stream stopped on exit");
            }
        }
        self.terminar_directo();
    }

    /// Estado del directo para la interfaz y avisos si se corta o pierde fotogramas.
    fn refrescar_directo(&mut self) {
        let d = obs::directo()
            .or_else(|| {
                obs::salidas().transmitiendo.then_some(obs::Directo {
                    activo: true,
                    ..obs::Directo::default()
                })
            })
            .filter(|d| d.activo || d.reconectando);
        let Some(d) = d else {
            if self.directo().is_some() {
                self.avisar(t!("plus.recording.live_stopped"), false);
            }
            self.terminar_directo();
            return;
        };
        if self.plataforma.is_none() {
            self.plataforma = obs::plataforma().ok().flatten();
        }
        let (s0, t0) = self.cuenta_directo;
        self.cuenta_directo = (d.saltados, d.total);
        if pierde_fotogramas(d.saltados.saturating_sub(s0), d.total.saturating_sub(t0))
            && self
                .aviso_perdidos
                .is_none_or(|t| t.elapsed() >= AVISO_PERDIDOS)
        {
            self.aviso_perdidos = Some(Instant::now());
            self.avisar(t!("plus.recording.live_dropping_frames"), true);
        }
        let duracion = if d.duracion.is_zero() {
            self.directo_desde.map(|t| t.elapsed()).unwrap_or_default()
        } else {
            d.duracion
        };
        if let Ok(mut g) = self.directo.lock() {
            *g = Some(EnDirecto {
                plataforma: self.plataforma.clone(),
                duracion,
                reconectando: d.reconectando,
            });
        }
    }

    /// Grabación de una sesión anterior que sigue en marcha: las marcas cuentan desde que
    /// se creó su archivo.
    fn retomar_grabacion(&mut self) {
        let Some(carpeta) = self.perfil.as_ref().and_then(|p| p.carpeta.clone()) else {
            return;
        };
        let creado = marcas::grabacion_de(&carpeta, SystemTime::UNIX_EPOCH)
            .and_then(|v| std::fs::metadata(v).ok())
            .and_then(|m| m.created().ok());
        if let Some(c) = creado {
            self.grabando_desde = Some(c);
            self.marcas.clear();
        }
    }

    /// Nueva grabación: marcas a cero y aviso si queda poco disco.
    fn empezo_grabacion(&mut self) {
        if self.config.grabar_siempre {
            self.marcar_inicio();
        }
    }

    fn marcar_inicio(&mut self) {
        self.grabando_desde = Some(SystemTime::now());
        self.marcas.clear();
        let carpeta = self.perfil.as_ref().and_then(|p| p.carpeta.clone());
        if let Some(a) = carpeta
            .as_deref()
            .and_then(marcas::espacio_libre)
            .and_then(|b| marcas::aviso_espacio(b, MBPS_GRABACION))
        {
            self.avisar(a, true);
        }
    }

    /// Al terminar: `<grabación> marcas.txt` con los momentos, si hubo alguno.
    fn guardar_marcas(&mut self) {
        let desde = self.grabando_desde.take();
        let marcas_sesion = std::mem::take(&mut self.marcas);
        let Some(desde) = desde else {
            return;
        };
        let Some(carpeta) = self.perfil.as_ref().and_then(|p| p.carpeta.clone()) else {
            return;
        };
        let antes = Duration::from_secs(CLIP_POR_DEFECTO.into()) / 2;
        let desde = desde - Duration::from_secs(10);
        match marcas::grabacion_de(&carpeta, desde) {
            Some(video) => {
                crate::retencion::apuntar(&video);
                // El resumen, los momentos y la compresión leen el original: cada uno espera
                // al anterior (la compresión lo reemplaza).
                let resumen = if self.config.resumen && marcas_sesion.len() >= 2 {
                    self.lanzar_resumen(&video, &marcas_sesion)
                } else {
                    None
                };
                if marcas_sesion.is_empty() {
                    self.despues_de_la_partida(&video, resumen);
                    return;
                }
                let ruta = marcas::ruta_marcas(&video);
                let mut texto = marcas::texto(&marcas_sesion, antes);
                if let Ok(previo) = std::fs::read_to_string(&ruta) {
                    // Grabación retomada: sus marcas anteriores se quedan; sin repetir «Inicio».
                    let nuevas = texto.split_once('\n').map_or("", |(_, r)| r);
                    texto = format!("{previo}{nuevas}");
                }
                match std::fs::write(&ruta, texto) {
                    Ok(()) => {
                        let archivo = ruta.file_name().unwrap_or_default().to_string_lossy();
                        self.avisar(
                            match marcas_sesion.len() {
                                1 => t!("plus.recording.marked_one", file = archivo),
                                n => t!("plus.recording.marked_many", n = n, file = archivo),
                            },
                            false,
                        )
                    }
                    Err(e) => tracing::warn!("plus: could not save the markers: {e}"),
                }
                // Con las marcas ya escritas: los momentos las usan.
                self.despues_de_la_partida(&video, resumen);
            }
            None => tracing::warn!("plus: recording not found to save the markers"),
        }
    }

    /// Momentos (si están activados) y compresión, en ese orden, tras el resumen.
    fn despues_de_la_partida(&self, video: &std::path::Path, resumen: Option<u32>) {
        let previo = if self.config.momentos {
            self.lanzar_momentos(video, resumen).or(resumen)
        } else {
            resumen
        };
        self.lanzar_compresion(video, previo);
    }

    /// `axolot --momentos --auto` sobre la partida, en un proceso aparte con prioridad baja.
    /// Devuelve su PID.
    fn lanzar_momentos(&self, video: &std::path::Path, tras: Option<u32>) -> Option<u32> {
        let salida = crate::momentos::salida_por_defecto();
        let mut hijo = match crate::momentos::lanzar_aparte(video, tras, &salida) {
            Ok(h) => h,
            Err(e) => {
                tracing::warn!("plus: could not launch the moment search: {e}");
                self.avisar(t!("plus.recording.moments_launch_failed"), true);
                return None;
            }
        };
        self.avisar(t!("plus.recording.moments_searching"), false);
        let (pid, tx, video) = (hijo.id(), self.avisar.clone(), video.to_path_buf());
        std::thread::spawn(move || {
            let ok = hijo.wait().is_ok_and(|s| s.success());
            let n = crate::momentos::clips_hechos(&salida, &video);
            let (texto, error) = match (ok, n) {
                (true, 0) => (t!("plus.recording.moments_none").to_owned(), false),
                (true, 1) => (
                    t!("plus.recording.moments_one", folder = salida.display()),
                    false,
                ),
                (true, n) => (
                    t!(
                        "plus.recording.moments_many",
                        n = n,
                        folder = salida.display()
                    ),
                    false,
                ),
                (false, _) => (t!("plus.recording.moments_failed").to_owned(), true),
            };
            let _ = tx.send(Aviso { texto, error });
        });
        Some(pid)
    }

    /// Resumen en segundo plano: tramos de la grabación alrededor de cada momento.
    /// Partida completa más ligera en segundo plano (los clips quedan como están).
    fn lanzar_compresion(&self, video: &std::path::Path, tras: Option<u32>) {
        let calidad = self.config.partida_calidad;
        if calidad == 0 {
            return;
        }
        match crate::comprimir::lanzar_aparte(video, calidad, tras) {
            Ok(_) => self.avisar(t!("plus.recording.compressing"), false),
            Err(e) => tracing::warn!("plus: could not launch the compression: {e}"),
        }
    }

    /// Devuelve el PID del proceso del resumen.
    fn lanzar_resumen(&self, video: &std::path::Path, m: &[(Duration, Origen)]) -> Option<u32> {
        let (tx, video, audio) = (self.avisar.clone(), video.to_path_buf(), self.config.audio);
        let tiempos: Vec<Duration> = m.iter().map(|(t, _)| *t).collect();
        self.avisar(
            t!("plus.recording.summary_preparing", n = tiempos.len()),
            false,
        );
        // Proceso aparte: termina aunque cierres chiaki justo después de jugar.
        let mut hijo = match crate::resumen::lanzar_aparte(&video, &tiempos, audio) {
            Ok(h) => h,
            Err(e) => {
                tracing::warn!("plus: could not launch the summary: {e}");
                self.avisar(t!("plus.recording.summary_failed"), true);
                return None;
            }
        };
        let pid = hijo.id();
        std::thread::spawn(move || {
            let ok = hijo.wait().is_ok_and(|s| s.success());
            let r = crate::resumen::ruta_resumen(&video);
            let _ = tx.send(if ok && r.is_file() {
                Aviso {
                    texto: t!(
                        "plus.recording.summary_ready",
                        file = r.file_name().unwrap_or_default().to_string_lossy()
                    ),
                    error: false,
                }
            } else {
                Aviso {
                    texto: t!("plus.recording.summary_failed").into(),
                    error: true,
                }
            });
        });
        Some(pid)
    }

    fn parar(&mut self) {
        let s = obs::salidas();
        if self.grabacion_mia && s.grabando {
            let v = self.ordenar(Accion::DetenerGrabacion);
            if !v.llego() {
                tracing::warn!("plus: OBS did not stop the recording ({v:?})");
            }
        }
        if self.bufer_mio && s.bufer {
            let v = self.ordenar(Accion::DetenerBufer);
            if !v.llego() {
                tracing::warn!("plus: OBS did not stop the replay buffer ({v:?})");
            }
        }
        if self.obs_mio {
            std::thread::sleep(Duration::from_secs(2));
            let s = obs::salidas();
            if s.grabando || s.bufer || s.ajenas() {
                tracing::info!("plus: OBS stays open (it has active outputs): {s:?}");
            } else {
                obs::cerrar();
                obs::olvidar_nuestro();
                tracing::info!("plus: OBS closed");
            }
        }
        if self.grabacion_mia {
            if let Some(c) = self.perfil.as_ref().and_then(|p| p.carpeta.clone()) {
                tracing::info!("plus: session recording in {}", c.display());
            }
            if !self.obs_mio {
                // OBS cierra el archivo justo después de parar.
                std::thread::sleep(Duration::from_secs(2));
            }
            self.guardar_marcas();
        }
        self.obs_mio = false;
        self.grabacion_mia = false;
        self.bufer_mio = false;
    }

    fn refrescar_estado(&self) {
        let grabando = obs::salidas().grabando;
        let v = if grabando { 2 } else { 1 };
        self.grabando.store(v, Ordering::Relaxed);
        // Partida que grabamos nosotros: si algo la pausó, se reanuda sola.
        if grabando && self.grabacion_mia && obs::reanudar_si_en_pausa(self.perfil.as_ref()) {
            self.avisar(t!("plus.recording.resumed_paused"), true);
        }
    }

    /// Menú rápido: graba si no graba y para si graba (abre OBS si hace falta).
    fn alternar_grabacion(&mut self) {
        if self.perfil.is_none() {
            self.perfil = obs::perfil();
        }
        if !obs::corriendo() {
            if self.config.clips {
                self.preparar_bufer();
            }
            self.preparar_directo();
            match obs::abrir(&self.escena, true, self.config.clips) {
                Ok(()) => {
                    self.obs_mio = true;
                    self.grabacion_mia = true;
                    self.bufer_mio = self.config.clips;
                    self.marcar_inicio();
                    self.grabando.store(2, Ordering::Relaxed);
                    self.avisar(t!("plus.recording.recording"), false);
                }
                Err(e) => self.avisar(e, true),
            }
            return;
        }
        if obs::salidas().grabando {
            let v = self.ordenar(Accion::DetenerGrabacion);
            if !v.llego() {
                self.avisar(v.explicar(t!("plus.recording.action_stop_recording")), true);
                return;
            }
            self.grabando.store(1, Ordering::Relaxed);
            self.avisar(t!("plus.recording.recording_stopped"), false);
            // OBS cierra el archivo justo después de parar; entonces van las marcas.
            std::thread::sleep(Duration::from_secs(2));
            self.guardar_marcas();
            self.grabacion_mia = false;
        } else {
            let v = self.ordenar(Accion::IniciarGrabacion);
            if !v.llego() {
                self.avisar(v.explicar(t!("plus.recording.action_record")), true);
                return;
            }
            self.grabacion_mia = true;
            self.marcar_inicio();
            self.grabando.store(2, Ordering::Relaxed);
            self.avisar(t!("plus.recording.recording"), false);
        }
    }

    fn pedir_clip(&mut self, origen: Origen, segundos: u32) {
        if !obs::corriendo() {
            self.avisar(t!("plus.recording.clips_obs_closed"), true);
            return;
        }
        if self.perfil.is_none() {
            self.perfil = obs::perfil();
        }
        if !obs::salidas().bufer {
            self.avisar(t!("plus.recording.clips_buffer_off"), true);
            return;
        }
        // En pausa OBS no guarda clips («Cannot save replays while paused»).
        obs::reanudar_si_en_pausa(self.perfil.as_ref());
        let previo = ultimo_clip_del_log(&log_actual());
        match self.ordenar(Accion::GuardarClip) {
            v @ (Via::SinAtajo | Via::Rechazada) => {
                let e = v.explicar(t!("plus.recording.action_save_buffer"));
                self.avisar(t!("plus.recording.clips_error", error = e), true);
                return;
            }
            v => self.clip_bloqueado = v == Via::Bloqueada,
        }
        self.clip = Some((Instant::now(), previo, origen, segundos));
        if let Some(d) = self.grabando_desde {
            let t = SystemTime::now().duration_since(d).unwrap_or_default();
            self.marcas.push((t, origen));
            capitulo(origen, t);
        }
        let bufer = self.segundos_bufer();
        self.avisar(
            match origen {
                Origen::Manual if segundos > bufer => t!(
                    "plus.recording.clip_saving_limited",
                    duration = recorte::duracion(bufer),
                    max = recorte::duracion(BUFER_SEGUNDOS)
                ),
                Origen::Manual => t!(
                    "plus.recording.clip_saving",
                    duration = recorte::duracion(segundos)
                ),
                Origen::Reaccion => t!("plus.recording.clip_saving_auto").to_owned(),
            },
            false,
        );
    }

    fn revisar_clip(&mut self) {
        let Some((desde, previo, origen, segundos)) = self.clip.clone() else {
            return;
        };
        let nuevo = ultimo_clip_del_log(&log_actual()).filter(|p| Some(p) != previo.as_ref());
        if let Some(p) = nuevo {
            self.clip = None;
            // Extra: sonido, carpeta y nombre con el juego (Ajustes → Extras → Grabación).
            let opciones = crate::clips::Opciones::leer();
            if let Some(s) = opciones.sonido {
                s.sonar();
            }
            let destino = crate::clips::destino(&p, &opciones, crate::clips::juego().as_deref());
            let nombre = destino
                .as_deref()
                .unwrap_or(&p)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let vertical = self.config.vertical;
            // El búfer guarda más de lo pedido: el clip se queda con sus últimos segundos.
            let recortar = (segundos < self.segundos_bufer()).then_some(segundos);
            let dur = recorte::duracion(segundos.min(self.segundos_bufer()));
            if origen == Origen::Reaccion || vertical || recortar.is_some() {
                self.avisar(
                    if vertical {
                        t!(
                            "plus.recording.clip_saved_versions",
                            duration = dur,
                            name = nombre
                        )
                    } else {
                        t!("plus.recording.clip_saved", duration = dur, name = nombre)
                    },
                    false,
                );
                let (tx, enc, aud) = (self.avisar.clone(), self.config.encuadre, self.config.audio);
                let (subs, idioma) = (self.config.subtitulos, self.config.idioma);
                std::thread::spawn(move || {
                    // OBS termina de cerrar el archivo justo después de anunciarlo.
                    std::thread::sleep(Duration::from_secs(2));
                    let p = colocar_clip(p, destino.as_deref());
                    if let Some(s) = recortar {
                        match recorte::ultimos(&p, s) {
                            Ok(()) => tracing::info!(
                                "plus: clip trimmed to the last {}",
                                recorte::duracion(s)
                            ),
                            Err(e) => {
                                tracing::warn!("plus: {e}");
                                let _ = tx.send(Aviso {
                                    texto: t!("plus.recording.clip_trim_failed").into(),
                                    error: true,
                                });
                            }
                        }
                    }
                    // Los automáticos llevan «(reacción)» en el nombre, para revisarlos.
                    let p = if origen == Origen::Reaccion {
                        renombrar_reaccion(&p)
                    } else {
                        p
                    };
                    if !vertical {
                        return;
                    }
                    let srt = subs
                        .then(crate::subtitulos::disponible)
                        .flatten()
                        .and_then(|w| match crate::subtitulos::transcribir(&w, &p, idioma) {
                            Ok(s) => s,
                            Err(e) => {
                                tracing::warn!("plus: subtitles: {e}");
                                None
                            }
                        });
                    // Vertical (TikTok, Reels, Shorts) con los subtítulos dentro, y 16:9 para
                    // YouTube sin ellos.
                    let versiones = [
                        (
                            "vertical",
                            vertical::convertir_con(&p, enc, aud, true, srt.as_deref()),
                        ),
                        (
                            "youtube",
                            vertical::convertir_para(&p, Destino::Youtube, aud, true, None),
                        ),
                    ];
                    for (que, r) in &versiones {
                        match r {
                            Ok(s) => {
                                tracing::info!("plus: {que} ready: {}", s.display());
                                // El .srt también queda al lado (TikTok y YouTube lo aceptan).
                                if let Some(t) = &srt {
                                    let _ = std::fs::copy(t, s.with_extension("srt"));
                                }
                            }
                            Err(e) => tracing::warn!("plus: {que} failed: {e}"),
                        }
                    }
                    if let Some(t) = &srt {
                        let _ = std::fs::remove_file(t);
                    }
                    let [(_, v), (_, y)] = &versiones;
                    let _ = tx.send(aviso_versiones(v.is_ok(), y.is_ok(), srt.is_some()));
                });
            } else {
                self.avisar(
                    t!("plus.recording.clip_saved", duration = dur, name = nombre),
                    false,
                );
                // Extra: aunque no haya nada más que hacerle, se mueve o renombra (y se apunta
                // para borrarlo por antigüedad).
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(2));
                    colocar_clip(p, destino.as_deref());
                });
            }
        } else if desde.elapsed() >= ESPERA_CLIP {
            self.clip = None;
            if self.clip_bloqueado {
                self.avisar(obs::aviso_admin(), true);
            } else {
                self.avisar(t!("plus.recording.clip_timeout"), true);
            }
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
        let grabando = Arc::new(AtomicU8::new(0));
        let estado = Arc::clone(&grabando);
        let desde = Arc::new(AtomicU64::new(0));
        let desde_hilo = Arc::clone(&desde);
        let directo = Arc::new(Mutex::new(None));
        let directo_hilo = Arc::clone(&directo);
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
                    clip_bloqueado: false,
                    parar_en: None,
                    grabando: estado,
                    clip: None,
                    grabando_desde: None,
                    marcas: Vec::new(),
                    avisar,
                    directo_mio: false,
                    directo_desde: None,
                    directo: directo_hilo,
                    plataforma: None,
                    cuenta_directo: (0, 0),
                    aviso_perdidos: None,
                };
                let mut refrescado: Option<Instant> = None;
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
                        Ok(Orden::Clip(o, s)) => e.pedir_clip(o, s),
                        Ok(Orden::AlternarGrabacion) => {
                            e.alternar_grabacion();
                            // Tras pulsar, el registro de OBS tarda: no pisar el estado nuevo.
                            refrescado = Some(Instant::now());
                        }
                        Ok(Orden::AlternarDirecto) => {
                            e.alternar_directo();
                            e.refrescar_directo();
                        }
                        Ok(Orden::Salir(listo)) => {
                            e.parar_directo();
                            if e.obs_mio || e.grabacion_mia || e.bufer_mio {
                                e.parar();
                            }
                            let _ = listo.send(());
                            break;
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => {
                            e.parar_directo();
                            e.parar();
                            break;
                        }
                    }
                    if e.parar_en.is_some_and(|t| Instant::now() >= t) {
                        e.parar_en = None;
                        e.parar();
                    }
                    e.revisar_clip();
                    if refrescado.is_none_or(|t| t.elapsed() >= REFRESCO_ESTADO) {
                        refrescado = Some(Instant::now());
                        e.refrescar_estado();
                        e.refrescar_directo();
                    }
                    let s = e
                        .grabando_desde
                        .and_then(|d| d.duration_since(UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_secs());
                    desde_hilo.store(s, Ordering::Relaxed);
                }
            });
        Grabacion {
            tx,
            directo,
            avisos: Mutex::new(avisos),
            carpeta: obs::perfil().and_then(|p| p.carpeta),
            grabando,
            desde,
        }
    }

    pub fn sesion_iniciada(&self, c: Config) {
        let _ = self.tx.send(Orden::Inicio(c));
    }

    pub fn sesion_terminada(&self) {
        let _ = self.tx.send(Orden::Fin);
    }

    /// F9 en el stream: los últimos [`CLIP_POR_DEFECTO`] segundos.
    pub fn guardar_clip(&self) {
        self.guardar_clip_de(CLIP_POR_DEFECTO);
    }

    /// F9 en el visor: los últimos `segundos` (hasta [`BUFER_SEGUNDOS`]).
    pub fn guardar_clip_de(&self, segundos: u32) {
        let s = segundos.clamp(1, BUFER_SEGUNDOS);
        let _ = self.tx.send(Orden::Clip(Origen::Manual, s));
    }

    /// Menú rápido: empezar o parar la grabación.
    pub fn alternar_grabacion(&self) {
        let _ = self.tx.send(Orden::AlternarGrabacion);
    }

    /// Menú rápido: empieza o para el directo (con la plataforma puesta en OBS).
    pub fn alternar_directo(&self) {
        let _ = self.tx.send(Orden::AlternarDirecto);
    }

    /// Directo en marcha (`None` si no hay; se refresca cada pocos segundos).
    pub fn directo(&self) -> Option<EnDirecto> {
        self.directo.lock().ok().and_then(|g| g.clone())
    }

    /// Desde cuándo graba la partida (si la grabación la empezó o la retomó chiaki).
    pub fn grabando_desde(&self) -> Option<SystemTime> {
        match self.desde.load(Ordering::Relaxed) {
            0 => None,
            s => Some(UNIX_EPOCH + Duration::from_secs(s)),
        }
    }

    /// Carpeta donde OBS deja la partida y los clips (la del perfil de OBS).
    pub fn carpeta(&self) -> Option<PathBuf> {
        self.carpeta.clone()
    }

    /// ¿OBS está grabando? `None` mientras aún no se sabe.
    pub fn grabando(&self) -> Option<bool> {
        match self.grabando.load(Ordering::Relaxed) {
            1 => Some(false),
            2 => Some(true),
            _ => None,
        }
    }

    /// Momento automático (reacción).
    pub fn guardar_momento(&self) {
        let _ = self
            .tx
            .send(Orden::Clip(Origen::Reaccion, CLIP_POR_DEFECTO));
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
    match crate::reacciones::Reacciones::iniciar(margen, move || g.guardar_momento()) {
        Ok(r) => {
            tracing::info!("plus: automatic moments on (margin {margen:.0} dB)");
            Some(r)
        }
        Err(e) => {
            tracing::warn!("plus: automatic moments: {e}");
            None
        }
    }
}

/// Configuración desde los ajustes de chiaki.
pub fn config_de(s: &chiaki_settings::Settings) -> Config {
    // Todo lo de grabar va con OBS: sin él queda apagado aunque el ajuste diga lo contrario.
    let obs = crate::obs::instalado();
    Config {
        grabar_siempre: obs && s.plus_grabar_siempre(),
        clips: obs && s.plus_clips(),
        vertical: s.plus_vertical(),
        encuadre: Encuadre::desde(&s.plus_vertical_encuadre()).unwrap_or(Encuadre::POR_DEFECTO),
        audio: Audio::desde(&s.plus_vertical_audio()).unwrap_or(Audio::JuegoMicro),
        subtitulos: s.plus_subtitulos(),
        idioma: idioma_de(&s.plus_subtitulos_idioma()),
        resumen: s.plus_resumen(),
        momentos: obs && s.plus_momentos_auto(),
        retencion_dias: s.plus_retencion_dias().clamp(0, 3650) as u32,
        partida_calidad: crate::comprimir::calidad_de(s.plus_partida_calidad()),
    }
}

/// Nombre del capítulo de la grabación para un clip o una reacción en `t`.
fn nombre_capitulo(origen: Origen, t: Duration) -> String {
    let s = t.as_secs();
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    let cuando = if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    };
    match origen {
        Origen::Manual => format!("Clip {cuando}"),
        Origen::Reaccion => format!("Momento {cuando}"),
    }
}

/// Marca un capítulo en la grabación de OBS (obs-websocket 5.5+, OBS 30.2+). Solo funciona
/// con Hybrid MP4, el formato de los perfiles de Axolot; si no se puede, no pasa nada (las
/// marcas siguen en `marcas.txt`).
fn capitulo(origen: Origen, t: Duration) {
    let nombre = nombre_capitulo(origen, t);
    let r = crate::obs_ws::con(|o| {
        o.pedir(
            "CreateRecordChapter",
            Some(serde_json::json!({ "chapterName": nombre })),
        )
    });
    if let Err(e) = r {
        tracing::debug!("plus: OBS did not mark chapter '{nombre}': {e:?}");
    }
}

/// Aviso al terminar las versiones de un clip.
fn aviso_versiones(vertical: bool, youtube: bool, subtitulos: bool) -> Aviso {
    let subs = if subtitulos {
        format!(" ({})", t!("plus.recording.with_subtitles"))
    } else {
        String::new()
    };
    let (texto, error) = match (vertical, youtube) {
        (true, true) => (
            t!(
                "plus.recording.versions_ready",
                subs = subs,
                folder = crate::carpetas::base().display()
            ),
            false,
        ),
        (true, false) => (
            t!(
                "plus.recording.versions_youtube_failed",
                subs = subs,
                folder = crate::carpetas::tiktok().display()
            ),
            true,
        ),
        (false, true) => (
            t!(
                "plus.recording.versions_tiktok_failed",
                folder = crate::carpetas::youtube().display()
            ),
            true,
        ),
        (false, false) => (t!("plus.recording.versions_failed").to_owned(), true),
    };
    Aviso { texto, error }
}

/// Vídeo más reciente de una carpeta (la partida en curso o el último clip).
pub fn ultimo_video(carpeta: &std::path::Path) -> Option<PathBuf> {
    std::fs::read_dir(carpeta)
        .ok()?
        .flatten()
        .filter(|e| {
            e.path()
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("mp4") || x.eq_ignore_ascii_case("mkv"))
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .max_by_key(|(t, _)| *t)
        .map(|(_, p)| p)
}

/// Linux: abre la carpeta con el gestor de archivos del escritorio (`xdg-open`; en Flatpak
/// pasa por el portal). Sin seleccionar el video: eso pide D-Bus (`FileManager1.ShowItems`).
#[cfg(not(windows))]
pub fn abrir_carpeta(carpeta: &std::path::Path) -> std::io::Result<()> {
    std::process::Command::new("xdg-open")
        .arg(carpeta)
        .spawn()
        .map(drop)
}

/// Abre la carpeta en el Explorador con el vídeo más reciente seleccionado.
#[cfg(windows)]
pub fn abrir_carpeta(carpeta: &std::path::Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    let mut c = std::process::Command::new("explorer.exe");
    match ultimo_video(carpeta) {
        // El Explorador quiere `/select,"ruta"` tal cual (con comillas solo en la ruta).
        Some(v) => c.raw_arg(format!("/select,\"{}\"", v.display())),
        None => c.arg(carpeta),
    };
    c.spawn().map(drop)
}

/// `Clip AV1_x.mp4` → `Clip AV1_x (reacción).mp4` (reintenta mientras OBS lo suelta).
/// Extra: mueve/renombra el clip si hace falta y lo apunta como clip de Axolot.
fn colocar_clip(p: PathBuf, destino: Option<&std::path::Path>) -> PathBuf {
    let p = match destino {
        Some(d) => crate::clips::colocar(&p, d),
        None => p,
    };
    crate::clips::apuntar(&p);
    p
}

fn renombrar_reaccion(p: &std::path::Path) -> PathBuf {
    let nuevo = nombre_reaccion(p);
    for _ in 0..5 {
        if std::fs::rename(p, &nuevo).is_ok() {
            // Extra: sigue siendo un clip de Axolot (para borrarlo por antigüedad).
            crate::clips::apuntar(&nuevo);
            return nuevo;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    tracing::warn!("plus: could not rename {}", p.display());
    p.to_path_buf()
}

fn nombre_reaccion(p: &std::path::Path) -> PathBuf {
    let base = p
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = p
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    p.with_file_name(format!("{base} (reacción){ext}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nombres_de_capitulo() {
        let s = Duration::from_secs;
        assert_eq!(nombre_capitulo(Origen::Manual, s(75)), "Clip 1:15");
        assert_eq!(
            nombre_capitulo(Origen::Reaccion, s(3600 + 62)),
            "Momento 1:01:02"
        );
        assert_eq!(nombre_capitulo(Origen::Manual, s(5)), "Clip 0:05");
    }

    #[test]
    fn nombra_los_clips_automaticos() {
        assert_eq!(
            nombre_reaccion(std::path::Path::new(r"D:\V\Clip AV1_1.mp4")),
            PathBuf::from(r"D:\V\Clip AV1_1 (reacción).mp4")
        );
    }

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
        assert!(!c.grabar_siempre, "sin partidas completas: solo clips");
        assert!(c.clips && c.vertical);
        assert!(DURACIONES.iter().all(|&d| d <= BUFER_SEGUNDOS));
        assert!(DURACIONES.contains(&CLIP_POR_DEFECTO));
        assert_eq!(c.audio, Audio::JuegoMicro);
        // TikTok a pantalla completa, sin bandas.
        assert_eq!(c.encuadre, Encuadre::Recorte);
        // Partida completa más ligera; clips en calidad original.
        assert_eq!(c.partida_calidad, 20);
    }

    #[test]
    fn encuentra_el_ultimo_video() {
        let dir = std::env::temp_dir().join(format!("chiaki-ultimo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(ultimo_video(&dir), None);
        std::fs::write(dir.join("viejo.mp4"), b"a").unwrap();
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(dir.join("Clip nuevo.mp4"), b"b").unwrap();
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(dir.join("marcas.txt"), b"c").unwrap();
        assert_eq!(ultimo_video(&dir), Some(dir.join("Clip nuevo.mp4")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn avisa_de_las_versiones() {
        chiaki_i18n::usar("es-419");
        let a = aviso_versiones(true, true, false);
        assert!(
            !a.error && a.texto.contains("TikTok/Shorts y YouTube"),
            "{}",
            a.texto
        );
        assert!(aviso_versiones(true, true, true)
            .texto
            .contains("(con subtítulos)"));
        assert!(aviso_versiones(true, false, false).error);
        assert!(aviso_versiones(false, false, false).error);
    }

    #[test]
    fn texto_del_directo() {
        chiaki_i18n::usar("es-419");
        let d = EnDirecto {
            plataforma: Some("Twitch".into()),
            duracion: Duration::from_secs(754),
            reconectando: false,
        };
        assert_eq!(d.texto(), "En vivo · 12:34");
        assert_eq!(reloj(Duration::from_secs(3723)), "1:02:03");
        assert_eq!(reloj(Duration::ZERO), "0:00");
        let r = EnDirecto {
            reconectando: true,
            ..d
        };
        assert_eq!(r.texto(), "Reconectando…");
        // Pérdidas: más del 5 % de un tramo de al menos un segundo.
        assert!(pierde_fotogramas(10, 180));
        assert!(!pierde_fotogramas(9, 180));
        assert!(!pierde_fotogramas(5, 20), "tramo corto");
    }
}
