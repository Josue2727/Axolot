// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Mando del PC con la capturadora. La PS5 manda la imagen por HDMI, pero un mando conectado
//! al PC (8BitDo, Xbox…) no llega a la consola. Aquí se abre una sesión de Remote Play igual
//! que la de PS-WRAP (chiaki-ng): el mando se anuncia como **DualSense** y la sesión lleva
//! vídeo a 360p y 60 fps que no se decodifica ni se muestra. Solo envía los botones y recibe
//! la vibración (la háptica de los juegos de PS5 se convierte en vibración clásica, como el
//! `haptic_override` de PS-WRAP). Se conecta al primer botón pulsado y, si la PS5 está en
//! reposo, la enciende.
//!
//! Las palancas «que iban a todos lados» eran un fallo del núcleo (bytes al revés en
//! `chiaki-core/src/feedback.rs`), no del mando. Para lo que quede, [`crate::diagnostico`]
//! resume en el log lo que manda el mando mientras se juega.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use chiaki_core::controller::{
    BUTTON_CROSS, BUTTON_DPAD_DOWN, BUTTON_DPAD_LEFT, BUTTON_DPAD_RIGHT, BUTTON_DPAD_UP,
    BUTTON_MOON, ControllerState,
};
use chiaki_core::session::{
    ConnectInfo, QuitReason, Session, SessionCallbacks, SessionEvent, quit_reason_string,
};
use chiaki_core::takion::DisableAudioVideo;
use chiaki_core::video::{ConnectVideoProfile, VideoFpsPreset, VideoResolutionPreset};
use chiaki_i18n::t;
use chiaki_input::asignacion::{MapaMando, MapasMando};
use chiaki_input::{GamepadEvent, GamepadManager, combine_states};
use chiaki_plus::consola::{self, DiscoveryHostState};

use crate::diagnostico::{Diagnostico, Entrada};
use crate::menu::{EstadoMando, TeclaMenu};

/// Cada cuánto se leen los mandos.
const SONDEO: Duration = Duration::from_millis(4);
/// Separación mínima entre dos envíos del estado del mando (como el stream normal).
const ENTRE_ENVIOS: Duration = Duration::from_millis(4);
/// Tras un fallo o un corte, no se reintenta antes de esto (y hace falta otro botón).
const PAUSA_TRAS_FALLO: Duration = Duration::from_secs(5);
/// Cuánto se espera a que la PS5 salga del reposo.
const ESPERA_ENCENDIDO: Duration = Duration::from_secs(45);
/// La vibración se aplica por tramos y se renueva mientras la PS5 la pida.
const TRAMO_VIBRACION: u32 = 150;
const RENOVAR_VIBRACION: Duration = Duration::from_millis(100);
/// La háptica llega a trozos mientras suena: si deja de llegar este tiempo, se para.
const FIN_HAPTICA: Duration = Duration::from_millis(120);

/// Aviso para el visor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvisoMando {
    pub texto: String,
    pub error: bool,
}

/// Órdenes del visor (menú rápido) al hilo del mando.
enum Orden {
    Conectar,
    Desconectar,
}

/// Lee los mandos del PC: Select + RB abre el menú rápido (y entonces el mando lo maneja) y,
/// con el ajuste `plus/mando_remoto`, el primer botón conecta el mando a la PS5.
pub struct Mando {
    parar: Arc<AtomicBool>,
    avisos: Receiver<AvisoMando>,
    teclas: Receiver<TeclaMenu>,
    ordenes: Sender<Orden>,
    menu: Arc<AtomicBool>,
    estado: Arc<AtomicU8>,
    /// Extra: lo que aprieta el teclado (ver `crate::teclado`).
    teclado: Arc<Mutex<ControllerState>>,
    con_teclado: bool,
    hilo: Option<JoinHandle<()>>,
}

/// Canales del hilo del mando.
struct Canales {
    parar: Arc<AtomicBool>,
    avisos: Sender<AvisoMando>,
    teclas: Sender<TeclaMenu>,
    ordenes: Receiver<Orden>,
    menu: Arc<AtomicBool>,
    estado: Arc<AtomicU8>,
    teclado: Arc<Mutex<ControllerState>>,
}

fn estado_a_u8(e: EstadoMando) -> u8 {
    match e {
        EstadoMando::Apagado => 0,
        EstadoMando::Esperando => 1,
        EstadoMando::Conectando => 2,
        EstadoMando::Conectado => 3,
        EstadoMando::Pausado => 4,
    }
}

fn u8_a_estado(v: u8) -> EstadoMando {
    match v {
        1 => EstadoMando::Esperando,
        2 => EstadoMando::Conectando,
        3 => EstadoMando::Conectado,
        4 => EstadoMando::Pausado,
        _ => EstadoMando::Apagado,
    }
}

impl Mando {
    /// Extra: `remote_play` = la consola de la capturadora puede tenerlo (ver
    /// `Fuente::remote_play`); si no, el mando solo maneja el menú y no se conecta a nada.
    pub fn iniciar(remote_play: bool) -> Mando {
        let ajustes = chiaki_settings::Settings::open(None).ok();
        let mandos = remote_play && ajustes.as_ref().is_none_or(|s| s.plus_mando_remoto());
        let teclado = remote_play && ajustes.as_ref().is_some_and(|s| s.plus_teclado_remoto());
        if !remote_play {
            tracing::info!(
                "plus: the console behind the capture card has no Remote Play: the PC controller only drives the menu"
            );
        }
        let config = Config {
            enviar: mandos || teclado,
            mandos,
            teclado,
            consola: ajustes.as_ref().and_then(consola_registrada),
            zona_muerta: ajustes
                .as_ref()
                .map_or(0, |s| s.stick_deadzone().clamp(0, 100) as u8),
            // Extra: la asignación de cada mando (Ajustes › Control › «Configurar controles…»).
            mapas: ajustes.as_ref().map(mapas_de).unwrap_or_default(),
        };
        if !config.mandos && remote_play {
            tracing::info!("plus: PC controller → PS5 disabled in Settings (the menu still works)");
        }
        if config.teclado {
            tracing::info!("plus: PC keyboard → PS5 enabled");
        }
        let con_teclado = config.teclado;
        if let Some(s) = &ajustes {
            chiaki_input::atajos::set_activos(s.plus_atajos_mando());
            chiaki_input::sdl::set_enderezar(s.plus_enderezar());
            // Extra: «Botones por posición» (Ajustes › Control).
            chiaki_input::sdl::set_botones_por_posicion(s.buttons_by_position());
        }
        drop(ajustes);
        let parar = Arc::new(AtomicBool::new(false));
        let menu = Arc::new(AtomicBool::new(false));
        let estado = Arc::new(AtomicU8::new(0));
        let teclado = Arc::new(Mutex::new(ControllerState::default()));
        let (avisos_tx, avisos) = mpsc::channel();
        let (teclas_tx, teclas) = mpsc::channel();
        let (ordenes, ordenes_rx) = mpsc::channel();
        let canales = Canales {
            parar: Arc::clone(&parar),
            avisos: avisos_tx,
            teclas: teclas_tx,
            ordenes: ordenes_rx,
            menu: Arc::clone(&menu),
            estado: Arc::clone(&estado),
            teclado: Arc::clone(&teclado),
        };
        let hilo = std::thread::Builder::new()
            .name("chiaki-captura-mando".into())
            .spawn(move || hilo(config, canales))
            .ok();
        Mando {
            parar,
            avisos,
            teclas,
            ordenes,
            menu,
            estado,
            teclado,
            con_teclado,
            hilo,
        }
    }

    /// Avisos pendientes para mostrar en pantalla.
    pub fn avisos(&self) -> Vec<AvisoMando> {
        self.avisos.try_iter().collect()
    }

    /// Teclas del menú que llegaron del mando.
    pub fn teclas_menu(&self) -> Vec<TeclaMenu> {
        self.teclas.try_iter().collect()
    }

    /// Con el menú abierto el mando lo maneja y la PS5 no recibe nada.
    pub fn menu_abierto(&self, abierto: bool) {
        self.menu.store(abierto, Ordering::Relaxed);
    }

    pub fn estado(&self) -> EstadoMando {
        u8_a_estado(self.estado.load(Ordering::Relaxed))
    }

    /// ¿Se juega también con el teclado? (Ajustes → Extras → «Teclado de la PC con la
    /// capturadora»).
    pub fn usa_teclado(&self) -> bool {
        self.con_teclado
    }

    /// Lo que aprieta ahora el teclado (ver `crate::teclado`).
    pub fn teclado(&self, e: ControllerState) {
        *self.teclado.lock().unwrap_or_else(|p| p.into_inner()) = e;
    }

    pub fn conectar(&self) {
        let _ = self.ordenes.send(Orden::Conectar);
    }

    pub fn desconectar(&self) {
        let _ = self.ordenes.send(Orden::Desconectar);
    }
}

impl Drop for Mando {
    fn drop(&mut self) {
        self.parar.store(true, Ordering::Relaxed);
        if let Some(h) = self.hilo.take() {
            let _ = h.join();
        }
    }
}

struct Config {
    /// Abrir la sesión con la PS5 (para el mando, el teclado o los dos).
    enviar: bool,
    /// Mandar el mando a la PS5 (si no, solo se usa para el menú).
    mandos: bool,
    /// Mandar el teclado a la PS5.
    teclado: bool,
    consola: Option<Consola>,
    /// Zona muerta general (%), para los mandos sin una propia.
    zona_muerta: u8,
    mapas: MapasMando,
}

/// Extra: las asignaciones de mando guardadas (como las del stream).
fn mapas_de(s: &chiaki_settings::Settings) -> MapasMando {
    MapasMando {
        por_clave: s
            .mandos_con_asignacion()
            .into_iter()
            .map(|clave| {
                let mapa = MapaMando::desde_pares(&s.asignacion_mando(&clave));
                (clave, mapa)
            })
            .collect(),
    }
}

/// Datos de la consola registrada en chiaki (las claves no salen nunca al log).
#[derive(Clone)]
struct Consola {
    ps5: bool,
    mac: [u8; 6],
    regist_key: [u8; chiaki_core::session::SESSION_AUTH_SIZE],
    morning: [u8; 0x10],
    pin: Option<Vec<u8>>,
}

fn consola_registrada(s: &chiaki_settings::Settings) -> Option<Consola> {
    let hosts = s.registered_hosts();
    // Con varias, la primera PS5 (este visor es para la PS5).
    let h = hosts
        .iter()
        .find(|h| h.target.is_ps5())
        .or_else(|| hosts.first())?;
    let pin = h.console_pin.trim();
    Some(Consola {
        ps5: h.target.is_ps5(),
        mac: *h.server_mac.mac(),
        regist_key: h.rp_regist_key,
        morning: h.rp_key,
        pin: (!pin.is_empty()).then(|| pin.as_bytes().to_vec()),
    })
}

/// Lo que cuenta la sesión al hilo del mando.
enum Suceso {
    Conectada,
    PidePin,
    Vibrar(u8, u8),
    /// Háptica de un juego de PS5 ya convertida en vibración (izquierda, derecha).
    Haptica(u8, u8),
    Fin(QuitReason, String),
}

struct Sucesos(Sender<Suceso>);

impl SessionCallbacks for Sucesos {
    fn event(&self, ev: SessionEvent) {
        let s = match ev {
            SessionEvent::Connected => Suceso::Conectada,
            SessionEvent::LoginPinRequest(_) => Suceso::PidePin,
            SessionEvent::Rumble { left, right, .. } => Suceso::Vibrar(left, right),
            SessionEvent::Quit { reason, reason_str } => Suceso::Fin(reason, reason_str),
            _ => return,
        };
        let _ = self.0.send(s);
    }

    /// Con DualSense activado, los juegos de PS5 mandan la vibración como audio háptico.
    fn haptics(&self, data: &[u8]) {
        if let Some(v) = chiaki_input::rumble::haptics_rumble(data, 1, 1) {
            let (l, r) = chiaki_input::rumble::rumble_u8(v);
            let _ = self.0.send(Suceso::Haptica(l, r));
        }
    }
}

/// Sesión de Remote Play abierta solo para el mando.
struct Activa {
    sesion: Session,
    sucesos: Receiver<Suceso>,
    conectada: bool,
    pin_enviado: bool,
    enviado: Option<ControllerState>,
    ultimo_envio: Instant,
    vibracion: (u8, u8),
    vibrado: Option<Instant>,
    /// Último trozo de háptica recibido (para pararla cuando deja de llegar).
    haptica: Option<Instant>,
}

impl Activa {
    fn cerrar(mut self) {
        self.sesion.stop();
        let _ = self.sesion.join();
        self.sesion.fini();
    }
}

/// ¿El jugador está usando el mando? (botón, gatillo o palanca a fondo; la deriva no cuenta).
pub fn hay_actividad(e: &ControllerState) -> bool {
    let palanca = |v: i16| v.unsigned_abs() > 20_000;
    e.buttons != 0
        || e.l2_state > 40
        || e.r2_state > 40
        || palanca(e.left_x)
        || palanca(e.left_y)
        || palanca(e.right_x)
        || palanca(e.right_y)
}

/// Estado combinado de todos los mandos del PC: tal cual (para el menú) y con la asignación y
/// la zona muerta de cada uno (lo que va a la PS5).
fn combinado(
    gp: &GamepadManager,
    mapas: &MapasMando,
    zona: u8,
) -> (ControllerState, ControllerState) {
    let mut crudos = Vec::new();
    let mut asignados = Vec::new();
    for (d, info) in gp.devices() {
        if let Some(s) = gp.state(&d) {
            asignados.push(mapas.aplicar(&info, &s, zona));
            crudos.push(s);
        }
    }
    (combine_states(&crudos), combine_states(&asignados))
}

/// Texto para el jugador cuando la sesión del mando termina. `None` = cierre normal.
pub fn texto_fin(razon: QuitReason, detalle: &str) -> Option<String> {
    let t = match razon {
        QuitReason::None | QuitReason::Stopped => return None,
        QuitReason::SessionRequestRpInUse => t!("capture.mando.en_uso").to_owned(),
        QuitReason::SessionRequestConnectionRefused | QuitReason::CtrlConnectionRefused => {
            t!("capture.mando.rechazado").to_owned()
        }
        QuitReason::StreamConnectionRemoteShutdown => t!("capture.mando.cerro").to_owned(),
        QuitReason::StreamConnectionRemoteDisconnected => t!("capture.mando.desconecto").to_owned(),
        QuitReason::CtrlUnknown if detalle.starts_with("login") => {
            t!("capture.mando.login", detalle = detalle)
        }
        otra if detalle.is_empty() => t!("capture.mando.corte", razon = quit_reason_string(otra)),
        otra => t!(
            "capture.mando.corte_detalle",
            razon = quit_reason_string(otra),
            detalle = detalle
        ),
    };
    Some(t)
}

/// Credencial del paquete de encendido, como `DiscoveryManager::SendWakeup` del cliente
/// original: el rp_regist_key es texto hexadecimal (hasta 8 cifras) relleno de ceros.
fn credencial(c: &Consola) -> Option<u64> {
    let largo = c
        .regist_key
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(c.regist_key.len());
    let texto = std::str::from_utf8(&c.regist_key[..largo]).ok()?;
    if texto.is_empty() || texto.len() > 8 {
        return None;
    }
    u64::from_str_radix(texto, 16).ok()
}

/// Busca la PS5, la enciende si hace falta y abre la sesión sin vídeo ni audio. `Err("")`
/// = se pidió parar mientras tanto.
fn abrir(c: &Consola, parar: &AtomicBool, avisar: &dyn Fn(&str, bool)) -> Result<Activa, String> {
    let buscar = |ms: u64| {
        let halladas = consola::buscar_consolas(c.ps5, Duration::from_millis(ms), false);
        consola::elegir(&halladas, &[c.mac]).cloned()
    };
    let mut host = buscar(1200).ok_or(t!("capture.mando.no_encuentro"))?;
    if host.state == DiscoveryHostState::Standby {
        avisar(t!("capture.mando.encendiendo"), false);
        let cred = credencial(c).ok_or(t!("capture.mando.clave_no_valida"))?;
        chiaki_core::discovery::wakeup(None, &host.host_addr, cred, c.ps5)
            .map_err(|e| t!("capture.mando.no_enciende", error = format!("{e:?}")))?;
        let hasta = Instant::now() + ESPERA_ENCENDIDO;
        loop {
            if parar.load(Ordering::Relaxed) {
                return Err(String::new());
            }
            if Instant::now() >= hasta {
                return Err(t!("capture.mando.encendido_tarde").into());
            }
            if let Some(h) = buscar(1000).filter(|h| h.state == DiscoveryHostState::Ready) {
                host = h;
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        // Recién encendida tarda un poco en aceptar Remote Play.
        std::thread::sleep(Duration::from_secs(3));
    }
    tracing::info!(
        "plus: PC controller → PS5 at {} (Remote Play as a DualSense, hidden 360p stream)",
        host.host_addr
    );
    let info = ConnectInfo {
        ps5: c.ps5,
        host: host.host_addr.clone(),
        regist_key: c.regist_key,
        morning: c.morning,
        video_profile: perfil_mando(),
        video_profile_auto_downgrade: true,
        enable_keyboard: false,
        // Como PS-WRAP y el stream normal: la PS5 lo trata como DualSense (los juegos de PS5
        // lo aceptan) y la háptica llega como audio, que aquí se convierte en vibración.
        enable_dualsense: true,
        // Sesión normal: la PS5 recibe las confirmaciones del vídeo como con PS-WRAP.
        audio_video_disabled: DisableAudioVideo::NoneDisabled,
        auto_regist: false,
        holepunch_session: None,
        rudp_sock: None,
        psn_account_id: [0; chiaki_core::regist::PSN_ACCOUNT_ID_SIZE],
        packet_loss_max: 0.01,
        enable_idr_on_fec_failure: true,
        av_reorder_timeout_us: 0,
    };
    let (tx, rx) = mpsc::channel();
    let mut sesion = Session::new(info, Arc::new(Sucesos(tx)))
        .map_err(|e| t!("capture.mando.no_prepara", error = format!("{e:?}")))?;
    sesion
        .start()
        .map_err(|e| t!("capture.mando.no_conecta", error = format!("{e:?}")))?;
    Ok(Activa {
        sesion,
        sucesos: rx,
        conectada: false,
        pin_enviado: false,
        enviado: None,
        ultimo_envio: Instant::now(),
        vibracion: (0, 0),
        vibrado: None,
        haptica: None,
    })
}

/// Perfil de vídeo de la sesión del mando: 360p (2 Mbps) a 60 fps como PS-WRAP. La imagen no
/// se usa; la sesión es la misma que la de un Remote Play normal.
fn perfil_mando() -> ConnectVideoProfile {
    ConnectVideoProfile::from_preset(VideoResolutionPreset::Res360p, VideoFpsPreset::Fps60)
}

/// Botones recién pulsados → teclas del menú (con repetición al mantener la cruceta).
#[derive(Default)]
struct LectorMenu {
    previo: u32,
    repetir: Option<(TeclaMenu, Instant)>,
}

/// Mantener la cruceta: primera repetición y luego cada cuánto.
const REPETIR_TRAS: Duration = Duration::from_millis(400);
const REPETIR_CADA: Duration = Duration::from_millis(110);

impl LectorMenu {
    fn leer(&mut self, botones: u32, ahora: Instant) -> Vec<TeclaMenu> {
        let nuevo = botones & !self.previo;
        self.previo = botones;
        let mut v = Vec::new();
        for (bit, t) in [
            (BUTTON_DPAD_UP, TeclaMenu::Arriba),
            (BUTTON_DPAD_DOWN, TeclaMenu::Abajo),
            (BUTTON_DPAD_LEFT, TeclaMenu::Izquierda),
            (BUTTON_DPAD_RIGHT, TeclaMenu::Derecha),
            (BUTTON_CROSS, TeclaMenu::Aceptar),
            (BUTTON_MOON, TeclaMenu::Cerrar),
        ] {
            if nuevo & bit != 0 {
                v.push(t);
                if bit_de_cruceta(t).is_some() {
                    self.repetir = Some((t, ahora + REPETIR_TRAS));
                }
            }
        }
        if let Some((t, cuando)) = self.repetir {
            let bit = bit_de_cruceta(t).unwrap_or(0);
            if botones & bit == 0 {
                self.repetir = None;
            } else if ahora >= cuando && v.is_empty() {
                v.push(t);
                self.repetir = Some((t, ahora + REPETIR_CADA));
            }
        }
        v
    }
}

/// Dirección de la cruceta de una tecla del menú (las que se repiten al mantener).
fn bit_de_cruceta(t: TeclaMenu) -> Option<u32> {
    match t {
        TeclaMenu::Arriba => Some(BUTTON_DPAD_UP),
        TeclaMenu::Abajo => Some(BUTTON_DPAD_DOWN),
        TeclaMenu::Izquierda => Some(BUTTON_DPAD_LEFT),
        TeclaMenu::Derecha => Some(BUTTON_DPAD_RIGHT),
        _ => None,
    }
}

fn hilo(config: Config, c: Canales) {
    let avisar = |texto: &str, error: bool| {
        // El aviso va en el idioma del usuario; el log, en inglés.
        let log = chiaki_i18n::al_ingles(texto);
        if error {
            tracing::warn!("plus: controller: {log}");
        } else {
            tracing::info!("plus: controller: {log}");
        }
        let _ = c.avisos.send(AvisoMando {
            texto: texto.to_owned(),
            error,
        });
    };
    let gp = match GamepadManager::new() {
        Ok(g) => g,
        Err(e) => {
            tracing::warn!("plus: controller: cannot read the PC controllers: {e}");
            return;
        }
    };
    let mut activa: Option<Activa> = None;
    let mut conectando: Option<Receiver<Result<Activa, String>>> = None;
    let mut pausado = false;
    let mut forzar = false;
    let mut no_antes_de = Instant::now();
    let mut avisado_sin_consola = false;
    let mut lector = LectorMenu::default();
    // Botones que había al cerrar el menú: no llegan a la PS5 hasta soltarlos.
    let mut tragados = 0u32;
    let mut diag = Diagnostico::default();

    while !c.parar.load(Ordering::Relaxed) {
        for ev in gp.poll() {
            if let GamepadEvent::Connected { info, .. } = ev {
                tracing::info!("plus: PC controller detected: {}", info.name);
            }
        }
        let (crudo, mut estado) = combinado(&gp, &config.mapas, config.zona_muerta);
        let ahora = Instant::now();

        // Menú rápido: Select + RB lo abre o lo cierra; abierto, el mando lo maneja.
        if chiaki_input::atajos::tomar_menu() {
            let _ = c.teclas.send(TeclaMenu::Alternar);
        }
        let en_menu = c.menu.load(Ordering::Relaxed);
        if en_menu {
            for t in lector.leer(crudo.buttons, ahora) {
                let _ = c.teclas.send(t);
            }
            tragados = estado.buttons;
            estado = ControllerState::default();
        } else {
            lector.leer(crudo.buttons, ahora);
            tragados &= estado.buttons;
            estado.buttons &= !tragados;
        }
        if !config.mandos {
            estado = ControllerState::default();
        }
        // Extra: el teclado se suma al mando (el visor lo suelta todo al abrir el menú).
        if config.teclado && !en_menu {
            let teclado = *c.teclado.lock().unwrap_or_else(|p| p.into_inner());
            estado = combine_states(&[estado, teclado]);
        }

        while let Ok(o) = c.ordenes.try_recv() {
            match o {
                Orden::Conectar => {
                    pausado = false;
                    forzar = true;
                    no_antes_de = ahora;
                }
                Orden::Desconectar => {
                    pausado = true;
                    forzar = false;
                    // Si estaba conectando, el hilo de la conexión la cierra al ver que nadie
                    // la recoge.
                    conectando = None;
                    if let Some(a) = activa.take() {
                        parar_vibracion(&gp);
                        a.cerrar();
                    }
                    avisar(t!("capture.mando.desconectado"), false);
                }
            }
        }

        if let Some(rx) = &conectando {
            match rx.try_recv() {
                Ok(Ok(a)) => {
                    activa = Some(a);
                    conectando = None;
                }
                Ok(Err(e)) => {
                    if !e.is_empty() {
                        avisar(&e, true);
                    }
                    conectando = None;
                    no_antes_de = Instant::now() + PAUSA_TRAS_FALLO;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => conectando = None,
            }
        }

        let quiere = forzar || (!en_menu && hay_actividad(&estado));
        if config.enviar
            && !pausado
            && activa.is_none()
            && conectando.is_none()
            && ahora >= no_antes_de
            && quiere
        {
            forzar = false;
            match &config.consola {
                None => {
                    if !avisado_sin_consola {
                        avisado_sin_consola = true;
                        avisar(t!("capture.mando.sin_consola"), true);
                    }
                    no_antes_de = ahora + PAUSA_TRAS_FALLO;
                }
                Some(cons) => {
                    avisar(t!("capture.mando.conectando"), false);
                    conectando = Some(conectar_aparte(
                        cons.clone(),
                        Arc::clone(&c.parar),
                        c.avisos.clone(),
                    ));
                }
            }
        }

        let mut fin = None;
        if let Some(a) = activa.as_mut() {
            while let Ok(s) = a.sucesos.try_recv() {
                match s {
                    Suceso::Conectada => {
                        a.conectada = true;
                        avisar(t!("capture.mando.conectado"), false);
                    }
                    Suceso::PidePin => match config.consola.as_ref().and_then(|c| c.pin.clone()) {
                        Some(pin) if !a.pin_enviado => {
                            a.pin_enviado = true;
                            let _ = a.sesion.set_login_pin(&pin);
                        }
                        _ => avisar(t!("capture.mando.pide_pin"), true),
                    },
                    Suceso::Vibrar(l, r) => {
                        a.vibracion = (l, r);
                        a.vibrado = None;
                        a.haptica = None;
                    }
                    Suceso::Haptica(l, r) => {
                        // Arranca al momento; los cambios se aplican al renovar (cada 100 ms).
                        if a.vibracion == (0, 0) {
                            a.vibrado = None;
                        }
                        a.vibracion = (l, r);
                        a.haptica = Some(Instant::now());
                    }
                    Suceso::Fin(razon, detalle) => fin = Some((razon, detalle)),
                }
            }
            if a.haptica.is_some_and(|t| t.elapsed() >= FIN_HAPTICA) {
                a.haptica = None;
                a.vibracion = (0, 0);
                a.vibrado = None;
            }
            if fin.is_none() && a.conectada {
                let enviar = a.enviado != Some(estado) && a.ultimo_envio.elapsed() >= ENTRE_ENVIOS;
                if enviar {
                    let _ = a.sesion.send_controller_state(&estado);
                    a.enviado = Some(estado);
                    a.ultimo_envio = Instant::now();
                }
                if let Some(l) = diag.anotar(&estado, enviar, Entrada::leer(), Instant::now()) {
                    tracing::info!("plus: controller (diagnostics) {l}");
                }
                let (l, r) = a.vibracion;
                let toca = a.vibrado.is_none_or(|t| t.elapsed() >= RENOVAR_VIBRACION);
                if toca && (l, r) != (0, 0) && !en_menu {
                    for (d, _) in gp.devices() {
                        gp.set_rumble(&d, l, r, TRAMO_VIBRACION);
                    }
                    a.vibrado = Some(Instant::now());
                } else if a.vibrado.is_none() {
                    parar_vibracion(&gp);
                    a.vibrado = Some(Instant::now());
                }
            }
        }
        if let Some((razon, detalle)) = fin {
            if let Some(t) = texto_fin(razon, &detalle) {
                avisar(&t, true);
            }
            parar_vibracion(&gp);
            if let Some(a) = activa.take() {
                a.cerrar();
            }
            no_antes_de = Instant::now() + PAUSA_TRAS_FALLO;
            diag = Diagnostico::default();
        }

        let e = if !config.enviar {
            EstadoMando::Apagado
        } else if pausado {
            EstadoMando::Pausado
        } else if activa.as_ref().is_some_and(|a| a.conectada) {
            EstadoMando::Conectado
        } else if activa.is_some() || conectando.is_some() {
            EstadoMando::Conectando
        } else {
            EstadoMando::Esperando
        };
        c.estado.store(estado_a_u8(e), Ordering::Relaxed);
        std::thread::sleep(SONDEO);
    }
    parar_vibracion(&gp);
    if let Some(a) = activa {
        a.cerrar();
    }
}

/// Busca/enciende la PS5 y abre la sesión en otro hilo (puede tardar hasta que la consola
/// despierte) para que el menú y los mandos sigan respondiendo.
fn conectar_aparte(
    c: Consola,
    parar: Arc<AtomicBool>,
    avisos: Sender<AvisoMando>,
) -> Receiver<Result<Activa, String>> {
    let (tx, rx) = mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("chiaki-captura-mando-conexion".into())
        .spawn(move || {
            let avisar = |texto: &str, error: bool| {
                let _ = avisos.send(AvisoMando {
                    texto: texto.to_owned(),
                    error,
                });
            };
            let r = abrir(&c, &parar, &avisar);
            // Nadie la recoge (desconectar o cierre del visor): se cierra aquí.
            if let Err(mpsc::SendError(Ok(a))) = tx.send(r) {
                a.cerrar();
            }
        });
    rx
}

fn parar_vibracion(gp: &GamepadManager) {
    for (d, _) in gp.devices() {
        gp.set_rumble(&d, 0, 0, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_deriva_no_cuenta_como_actividad() {
        let mut e = ControllerState::default();
        assert!(!hay_actividad(&e));
        e.left_x = 9_000;
        e.r2_state = 20;
        assert!(!hay_actividad(&e));
        e.left_x = -25_000;
        assert!(hay_actividad(&e));
        let b = ControllerState {
            buttons: 1,
            ..Default::default()
        };
        assert!(hay_actividad(&b));
    }

    #[test]
    fn el_mando_abre_una_sesion_normal() {
        let p = perfil_mando();
        assert_eq!((p.width, p.height, p.max_fps), (640, 360, 60));
        assert!(p.bitrate > 0);
    }

    #[test]
    fn explica_por_que_se_corta() {
        assert_eq!(texto_fin(QuitReason::Stopped, ""), None);
        assert_eq!(
            texto_fin(QuitReason::SessionRequestRpInUse, "").unwrap(),
            t!("capture.mando.en_uso")
        );
        let razon = quit_reason_string(QuitReason::CtrlUnknown);
        assert!(razon.contains("Unknown Ctrl Error"));
        assert_eq!(
            texto_fin(QuitReason::CtrlUnknown, "x").unwrap(),
            t!("capture.mando.corte_detalle", razon = razon, detalle = "x")
        );
        assert_eq!(
            texto_fin(QuitReason::CtrlUnknown, "").unwrap(),
            t!("capture.mando.corte", razon = razon)
        );
        // La PS5 rechaza el login (estado 0x2): se dice en claro, sin «Unknown».
        assert_eq!(
            texto_fin(QuitReason::CtrlUnknown, "login 0x2").unwrap(),
            t!("capture.mando.login", detalle = "login 0x2")
        );
        // «Server shutting down» también llega al cambiar de control en la PS5: no decir solo
        // que se apagó.
        assert_eq!(
            texto_fin(QuitReason::StreamConnectionRemoteShutdown, "").unwrap(),
            t!("capture.mando.cerro")
        );
    }

    #[test]
    fn la_cruceta_maneja_el_menu_y_repite() {
        let mut l = LectorMenu::default();
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        assert_eq!(l.leer(BUTTON_DPAD_DOWN, t0), vec![TeclaMenu::Abajo]);
        assert!(l.leer(BUTTON_DPAD_DOWN, ms(200)).is_empty());
        assert_eq!(l.leer(BUTTON_DPAD_DOWN, ms(410)), vec![TeclaMenu::Abajo]);
        assert!(l.leer(BUTTON_DPAD_DOWN, ms(450)).is_empty());
        assert_eq!(l.leer(BUTTON_DPAD_DOWN, ms(530)), vec![TeclaMenu::Abajo]);
        assert!(l.leer(0, ms(600)).is_empty());
        assert_eq!(l.leer(BUTTON_CROSS, ms(700)), vec![TeclaMenu::Aceptar]);
        assert!(
            l.leer(BUTTON_CROSS, ms(800)).is_empty(),
            "mantener A no repite"
        );
        assert_eq!(l.leer(BUTTON_MOON, ms(900)), vec![TeclaMenu::Cerrar]);
        // ← mantenido también se repite (volumen).
        assert_eq!(
            l.leer(BUTTON_DPAD_LEFT, ms(1000)),
            vec![TeclaMenu::Izquierda]
        );
        assert_eq!(
            l.leer(BUTTON_DPAD_LEFT, ms(1410)),
            vec![TeclaMenu::Izquierda]
        );
        assert_eq!(
            l.leer(BUTTON_DPAD_RIGHT, ms(1500)),
            vec![TeclaMenu::Derecha]
        );
    }

    #[test]
    fn el_estado_va_y_vuelve() {
        for e in [
            EstadoMando::Apagado,
            EstadoMando::Esperando,
            EstadoMando::Conectando,
            EstadoMando::Conectado,
            EstadoMando::Pausado,
        ] {
            assert_eq!(u8_a_estado(estado_a_u8(e)), e);
        }
    }

    #[test]
    fn credencial_de_encendido() {
        let c = Consola {
            ps5: true,
            mac: [0; 6],
            regist_key: {
                let mut k = [0u8; chiaki_core::session::SESSION_AUTH_SIZE];
                k[..8].copy_from_slice(b"1a2b3c4d");
                k
            },
            morning: [0; 16],
            pin: None,
        };
        assert_eq!(credencial(&c), Some(0x1a2b_3c4d));
        let mut mala = c.clone();
        mala.regist_key = [0; chiaki_core::session::SESSION_AUTH_SIZE];
        assert_eq!(credencial(&mala), None);
        mala.regist_key[..3].copy_from_slice(b"xyz");
        assert_eq!(credencial(&mala), None);
    }
}
