//! ControllerHandle: `GamepadManager` (gilrs) + `DualSenseManager` (hidapi)
//! mit Poll-Threads → UiEvents; `active_controller_state()` für die Session.
//!
//! Beide Manager sind optional: schlägt gilrs/hidapi fehl (kein Gerät/
//! Treiber), läuft die UI ohne den jeweiligen Teil weiter.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use chiaki_core::controller::ControllerState;
use chiaki_input::asignacion::{MapaMando, MapasMando};
use chiaki_input::{combine_states, DeviceId, DualSenseManager, GamepadManager};
use chiaki_settings::settings::Settings;

use super::events::{UiEvent, UiEventSender};

#[derive(Clone)]
pub struct ControllerHandle {
    gamepad: Arc<Mutex<Option<GamepadManager>>>,
    dualsense: Arc<Mutex<Option<DualSenseManager>>>,
    stop: Arc<AtomicBool>,
    /// Extra: la asignación de cada mando (Ajustes › Control › «Configurar controles…»).
    mapas: Arc<RwLock<MapasMando>>,
}

/// Extra: lo que lee el hilo que manda el mando a la consola (`chiaki_input::envio`).
impl chiaki_input::envio::Mandos for ControllerHandle {
    fn asignado(&self, zona: u8) -> chiaki_core::controller::ControllerState {
        self.estados(zona).1
    }
}

impl ControllerHandle {
    /// Para las pruebas de la interfaz y las capturas de diseño (`captura_ui`): sin SDL ni
    /// mandos.
    pub(crate) fn sin_mandos() -> Self {
        Self {
            gamepad: Arc::new(Mutex::new(None)),
            dualsense: Arc::new(Mutex::new(None)),
            stop: Arc::new(AtomicBool::new(true)),
            mapas: Arc::new(RwLock::new(MapasMando::default())),
        }
    }
}

/// Extra: las asignaciones de mando guardadas en los ajustes.
pub fn mapas_desde_ajustes(s: &Settings) -> MapasMando {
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

impl ControllerHandle {
    /// Startet beide Manager + Poll-Threads. Fehler werden geloggt und
    /// führen NICHT zum Fehler (UI bleibt lauffähig).
    pub fn start(events: UiEventSender, poll_interval_ms: u64) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        // Extra: los mandos se inician en otro hilo. Si un mando deja de responder (visto con
        // un DualSense Edge por USB), SDL_Init y la lista HID de Windows se quedan esperando, y
        // antes la ventana de Axolot no aparecía nunca. Ahora la app abre igual y los mandos se
        // suman cuando terminan de iniciarse.
        let handle = Self {
            gamepad: Arc::new(Mutex::new(None)),
            dualsense: Arc::new(Mutex::new(None)),
            stop: Arc::clone(&stop),
            mapas: Arc::new(RwLock::new(MapasMando::default())),
        };
        let h = handle.clone();
        let iniciar = move || {
            let gamepad = match GamepadManager::new() {
                Ok(m) => {
                    let events = events.clone();
                    // Callback läuft im Poll-Thread: Fn(GamepadEvent).
                    let handle = m.spawn_poll_thread(poll_interval_ms, move |ev| {
                        events.send(UiEvent::Controller(ev));
                    });
                    // JoinHandle droppen = Thread detachiert; Stop läuft über
                    // stop_poll_thread() (der Thread hält seine eigenen Arc-Klone).
                    std::mem::forget(handle);
                    Some(m)
                }
                Err(err) => {
                    tracing::warn!("GamepadManager unavailable: {err}");
                    None
                }
            };

            let dualsense = match DualSenseManager::new() {
                Ok(m) => {
                    let events = events.clone();
                    let handle = m.spawn_read_thread(poll_interval_ms, move |ev| {
                        events.send(UiEvent::Controller(ev));
                    });
                    std::mem::forget(handle);
                    Some(m)
                }
                Err(err) => {
                    tracing::warn!("DualSenseManager unavailable: {err}");
                    None
                }
            };

            if h.stop.load(Ordering::Relaxed) {
                if let Some(gp) = gamepad.as_ref() {
                    gp.stop_poll_thread();
                }
                if let Some(ds) = dualsense.as_ref() {
                    ds.stop_read_thread();
                }
                return;
            }
            *h.gamepad.lock().unwrap_or_else(|e| e.into_inner()) = gamepad;
            *h.dualsense.lock().unwrap_or_else(|e| e.into_inner()) = dualsense;
            tracing::info!("controllers: ready");
        };
        if let Err(e) = std::thread::Builder::new()
            .name("chiaki-ui-mandos".into())
            .spawn(iniciar)
        {
            tracing::warn!("controllers: could not start the controllers thread: {e}");
        }
        handle
    }

    /// Geräteseite (UI: Controller-Liste).
    pub fn devices(&self) -> Vec<(chiaki_input::DeviceId, chiaki_input::GamepadDeviceInfo)> {
        let mut out = Vec::new();
        if let Some(gp) = self.gamepad.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            out.extend(gp.devices());
        }
        if let Some(ds) = self.dualsense.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            out.extend(ds.devices());
        }
        out
    }

    /// Kombinierter Controller-State aller Geräte (chiaki_input::combine_states).
    /// Für `Session::send_controller_state()`.
    pub fn active_controller_state(&self) -> ControllerState {
        let mut states = Vec::new();
        if let Some(gp) = self.gamepad.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            for (device, _) in gp.devices() {
                if let Some(state) = gp.state(&device) {
                    states.push(state);
                }
            }
        }
        if let Some(ds) = self.dualsense.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            for (device, _) in ds.devices() {
                if let Some(state) = ds.state(&device) {
                    states.push(state);
                }
            }
        }
        combine_states(&states)
    }

    // -- Extra: asignación de controles ---------------------------------------

    /// Cambia las asignaciones en uso (al abrir la app y al tocar algo en la pantalla de
    /// asignación). Vale desde el siguiente estado que se mande a la consola.
    pub fn set_mapas(&self, mapas: MapasMando) {
        *self.mapas.write().unwrap_or_else(|e| e.into_inner()) = mapas;
    }

    /// Lo que leen los mandos (como [`Self::active_controller_state`]) y lo que recibe la
    /// consola: cada mando con su asignación y su zona muerta (`zona_general` si no tiene
    /// propia), todos juntos.
    pub fn estados(&self, zona_general: u8) -> (ControllerState, ControllerState) {
        let mapas = self.mapas.read().unwrap_or_else(|e| e.into_inner());
        let mut crudos = Vec::new();
        let mut asignados = Vec::new();
        let mut sumar = |info: &chiaki_input::GamepadDeviceInfo, s: ControllerState| {
            asignados.push(mapas.aplicar(info, &s, zona_general));
            crudos.push(s);
        };
        if let Some(gp) = self.gamepad.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            for (device, info) in gp.devices() {
                if let Some(state) = gp.state(&device) {
                    sumar(&info, state);
                }
            }
        }
        if let Some(ds) = self.dualsense.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            for (device, info) in ds.devices() {
                if let Some(state) = ds.state(&device) {
                    sumar(&info, state);
                }
            }
        }
        (combine_states(&crudos), combine_states(&asignados))
    }

    /// Lo que lee un mando ahora, sin asignación (vista en vivo de la pantalla de asignación).
    pub fn estado_crudo(&self, device: &DeviceId) -> Option<ControllerState> {
        if let DeviceId::NativeDualSense(_) = device {
            return self
                .dualsense
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()?
                .state(device);
        }
        self.gamepad
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()?
            .state(device)
    }

    /// Prueba de vibración en un mando (`0, 0` la para; el DualSense no se para solo).
    pub fn vibrar(&self, device: &DeviceId, fuerte: u8, debil: u8, ms: u32) {
        if let DeviceId::NativeDualSense(_) = device {
            if let Some(ds) = self.dualsense.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                if let Err(e) = ds.set_rumble(Some(device), fuerte, debil) {
                    tracing::debug!("input mapping: rumble test failed: {e}");
                }
            }
            return;
        }
        if let Some(gp) = self.gamepad.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            gp.set_rumble(device, fuerte, debil, ms);
        }
    }

    // -- Session-Feedback (StreamView-Agent): dünne Durchleitungen an die
    // Manager — Port der controller->SetRumble/SetTriggerEffects-Aufrufe aus
    // streamsession.cpp. rein additiv, kein Bestandsverhalten geändert.

    /// Rumble für alle angeschlossenen Controller (CHIAKI_EVENT_RUMBLE).
    pub fn set_rumble(&self, left: u8, right: u8) {
        if let Some(gp) = self.gamepad.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            for (device, _) in gp.devices() {
                gp.set_rumble(&device, left, right, 120);
            }
        }
        if let Some(ds) = self.dualsense.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = ds.set_rumble(None, left, right);
        }
    }

    /// Adaptive-Trigger-Effekte (CHIAKI_EVENT_TRIGGER_EFFECTS, nur DualSense).
    pub fn set_trigger_effects(
        &self,
        type_left: u8,
        data_left: &[u8; 10],
        type_right: u8,
        data_right: &[u8; 10],
    ) {
        if let Some(ds) = self.dualsense.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = ds.set_trigger_effects(None, type_left, data_left, type_right, data_right);
        }
    }

    /// DualSense-Intensität (CHIAKI_EVENT_HAPTIC_INTENSITY).
    pub fn set_haptic_intensity(&self, intensity: u8) {
        if let Some(ds) = self.dualsense.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = ds.set_haptic_intensity(None, intensity);
        }
    }

    /// Effekte zurücksetzen (Session-Abbau wie im C++).
    pub fn clear_effects(&self) {
        if let Some(ds) = self.dualsense.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = ds.clear_effects(None);
        }
        self.set_rumble(0, 0);
    }

    /// Poll-Threads stoppen (App-Ende).
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(gp) = self.gamepad.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            gp.stop_poll_thread();
        }
        if let Some(ds) = self.dualsense.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            ds.stop_read_thread();
        }
    }
}
