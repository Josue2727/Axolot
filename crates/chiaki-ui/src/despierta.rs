//! Extra: que la pantalla no se apague mientras se juega solo con el mando.
//!
//! Windows y los escritorios de Linux cuentan el teclado y el ratón como actividad, pero no
//! siempre el mando: tras unos minutos de stream jugando solo con él, la pantalla se apagaba o
//! se bloqueaba. Durante el stream, cada uso del mando cuenta como actividad (como en
//! chiaki-ng #556): botones, gatillos o sticks fuera de la zona muerta, pero no el giroscopio,
//! que cambia aunque el mando esté quieto en la mesa. Sin usar el mando, la pantalla se apaga
//! cuando digan los ajustes de energía del sistema.
//!
//! - Windows: `SetThreadExecutionState` sin `ES_CONTINUOUS`, que reinicia los contadores de
//!   inactividad como una tecla (no frena el salvapantallas, ver la documentación).
//! - Linux: `org.freedesktop.ScreenSaver.Inhibit` (GNOME y KDE; GNOME no tiene
//!   `SimulateUserActivity`), que se suelta [`SOLTAR`] después del último uso.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use chiaki_core::controller::{ControllerState, ANALOG_BUTTON_L2, ANALOG_BUTTON_R2};
use chiaki_input::{DeviceId, GamepadEvent};

/// Cada cuánto, como mucho, se avisa al sistema (sus tiempos de apagado son de minutos).
const CADA: Duration = Duration::from_secs(20);

/// Linux: cuánto dura el pedido de no apagar la pantalla después del último uso del mando.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const SOLTAR: Duration = Duration::from_secs(60);

/// Lo que se mira del mando: botones, gatillos y sticks en pasos gruesos. Lo que no llega a un
/// paso (la zona muerta, el ruido del gatillo en reposo) no cuenta.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
struct Huella {
    botones: u32,
    gatillos: (u8, u8),
    sticks: [i8; 4],
}

impl Huella {
    fn de(s: &ControllerState) -> Self {
        // Un cuarto del recorrido: el desvío de un stick gastado queda adentro.
        let paso = |v: i16| (v / 8192) as i8;
        Huella {
            // Los bits de gatillo analógico se encienden con cualquier valor: se miran los
            // gatillos en pasos, como los sticks.
            botones: s.buttons & !(ANALOG_BUTTON_L2 | ANALOG_BUTTON_R2),
            gatillos: (s.l2_state >> 6, s.r2_state >> 6),
            sticks: [
                paso(s.left_x),
                paso(s.left_y),
                paso(s.right_x),
                paso(s.right_y),
            ],
        }
    }

    fn en_reposo(&self) -> bool {
        *self == Huella::default()
    }
}

#[derive(Default)]
struct Despierta {
    huellas: HashMap<DeviceId, Huella>,
    avisado: Option<Instant>,
}

impl Despierta {
    /// ¿Este evento es uso del mando y toca avisar al sistema?
    fn evento(&mut self, ev: &GamepadEvent, ahora: Instant) -> bool {
        let usado = match ev {
            GamepadEvent::Connected { device, state, .. } => {
                self.huellas.insert(device.clone(), Huella::de(state));
                false
            }
            GamepadEvent::Disconnected(device) => {
                self.huellas.remove(device);
                false
            }
            GamepadEvent::StateUpdated { device, state } => {
                let huella = Huella::de(state);
                let antes = self.huellas.insert(device.clone(), huella);
                // Se movió algo, o hay algo apretado (un gatillo sostenido en una carrera).
                antes.is_some_and(|a| a != huella) || !huella.en_reposo()
            }
            GamepadEvent::MicButtonPush(_) => true,
        };
        if !usado || self.avisado.is_some_and(|t| ahora.duration_since(t) < CADA) {
            return false;
        }
        self.avisado = Some(ahora);
        true
    }
}

static ESTADO: Mutex<Option<Despierta>> = Mutex::new(None);

/// Un evento de mando. `en_stream`: solo durante el stream cuenta como actividad (las huellas
/// se siguen igual, para no confundir el primer evento del stream con un movimiento).
pub(crate) fn mando(ev: &GamepadEvent, en_stream: bool) {
    let avisar = {
        let mut estado = ESTADO.lock().unwrap_or_else(|e| e.into_inner());
        let d = estado.get_or_insert_with(Despierta::default);
        d.evento(ev, Instant::now()) && en_stream
    };
    if avisar {
        sistema::actividad();
    }
}

#[cfg(windows)]
mod sistema {
    use windows::Win32::System::Power::{
        SetThreadExecutionState, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
    };

    pub(super) fn actividad() {
        // Sin ES_CONTINUOUS no queda nada pedido que haya que soltar: solo se reinician los
        // contadores de inactividad de la pantalla y del sistema.
        // SAFETY: sin punteros; se puede llamar desde cualquier hilo.
        let antes = unsafe { SetThreadExecutionState(ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED) };
        if antes.0 == 0 {
            tracing::debug!("keep awake: SetThreadExecutionState failed");
        }
    }
}

#[cfg(target_os = "linux")]
mod sistema {
    use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
    use std::sync::OnceLock;
    use std::time::Instant;

    use super::SOLTAR;

    const SERVICIO: &str = "org.freedesktop.ScreenSaver";
    const RUTA: &str = "/org/freedesktop/ScreenSaver";

    /// El hilo que habla con D-Bus (las llamadas bloquean: fuera del hilo de la ventana).
    static HILO: OnceLock<Option<Sender<()>>> = OnceLock::new();

    pub(super) fn actividad() {
        let hilo = HILO.get_or_init(|| {
            let (tx, rx) = mpsc::channel();
            std::thread::Builder::new()
                .name("axolot-despierta".into())
                .spawn(move || correr(rx))
                .inspect_err(|e| tracing::warn!("keep awake: could not start its thread: {e}"))
                .ok()?;
            Some(tx)
        });
        // Si el hilo terminó (no hay servicio), el envío falla y no pasa nada.
        if let Some(tx) = hilo {
            let _ = tx.send(());
        }
    }

    fn correr(rx: Receiver<()>) {
        let conexion = match zbus::blocking::Connection::session() {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!(
                    "keep awake: no D-Bus session bus ({e}); the screen may turn off while \
                     playing with only a controller"
                );
                return;
            }
        };
        let mut cookie: Option<u32> = None;
        let mut ultimo = Instant::now();
        loop {
            let llegada = match cookie {
                Some(_) => rx.recv_timeout(SOLTAR.saturating_sub(ultimo.elapsed())),
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match llegada {
                Ok(()) => {
                    ultimo = Instant::now();
                    if cookie.is_none() {
                        match inhibir(&conexion) {
                            Ok(c) => {
                                tracing::debug!("keep awake: screen idle inhibited");
                                cookie = Some(c);
                            }
                            Err(e) => {
                                // Sway, Hyprland o niri no tienen el servicio.
                                tracing::warn!(
                                    "keep awake: {SERVICIO} is not available ({e}); the screen \
                                     may turn off while playing with only a controller"
                                );
                                return;
                            }
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => soltar(&conexion, cookie.take()),
                Err(RecvTimeoutError::Disconnected) => {
                    soltar(&conexion, cookie.take());
                    return;
                }
            }
        }
    }

    fn inhibir(conexion: &zbus::blocking::Connection) -> zbus::Result<u32> {
        let respuesta = conexion.call_method(
            Some(SERVICIO),
            RUTA,
            Some(SERVICIO),
            "Inhibit",
            &("Axolot", "Playing with a controller"),
        )?;
        respuesta.body().deserialize::<u32>()
    }

    fn soltar(conexion: &zbus::blocking::Connection, cookie: Option<u32>) {
        let Some(cookie) = cookie else { return };
        match conexion.call_method(Some(SERVICIO), RUTA, Some(SERVICIO), "UnInhibit", &cookie) {
            Ok(_) => tracing::debug!("keep awake: screen idle allowed again"),
            Err(e) => tracing::debug!("keep awake: UnInhibit failed: {e}"),
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod sistema {
    pub(super) fn actividad() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn estado() -> ControllerState {
        ControllerState::default()
    }

    fn cambio(state: ControllerState) -> GamepadEvent {
        GamepadEvent::StateUpdated {
            device: DeviceId::Gilrs(1),
            state,
        }
    }

    #[test]
    fn el_mando_quieto_no_cuenta_y_usarlo_si() {
        let mut d = Despierta::default();
        let t = Instant::now();
        // El giroscopio y el ruido del gatillo cambian solos: no es uso.
        let mut quieto = estado();
        d.evento(&cambio(quieto), t);
        quieto.gyro_x = 0.3;
        quieto.l2_state = 12;
        quieto.buttons |= ANALOG_BUTTON_L2;
        quieto.left_x = 4000;
        assert!(!d.evento(&cambio(quieto), t));

        let mut boton = quieto;
        boton.buttons |= chiaki_core::controller::BUTTON_CROSS;
        assert!(d.evento(&cambio(boton), t + Duration::from_secs(1)));
        // Ya se avisó: hasta que pase CADA no se vuelve a avisar.
        assert!(!d.evento(&cambio(quieto), t + Duration::from_secs(2)));
        let mut stick = quieto;
        stick.right_y = -30000;
        assert!(d.evento(&cambio(stick), t + CADA + Duration::from_secs(2)));
    }

    #[test]
    fn un_gatillo_sostenido_cuenta() {
        let mut d = Despierta::default();
        let t = Instant::now();
        let mut acelerando = estado();
        acelerando.r2_state = 255;
        d.evento(&cambio(acelerando), t);
        // Mismo estado, pero apretado: sigue contando cada CADA.
        assert!(d.evento(&cambio(acelerando), t + CADA));
    }

    #[test]
    fn conectar_y_el_microfono() {
        let mut d = Despierta::default();
        let t = Instant::now();
        let conectado = GamepadEvent::Connected {
            device: DeviceId::Gilrs(1),
            info: chiaki_input::GamepadDeviceInfo::from_vid_pid(None, None),
            state: estado(),
        };
        assert!(!d.evento(&conectado, t));
        assert!(d.evento(&GamepadEvent::MicButtonPush(DeviceId::Gilrs(1)), t));
        assert!(!d.evento(&GamepadEvent::Disconnected(DeviceId::Gilrs(1)), t));
        assert!(d.huellas.is_empty());
    }
}
