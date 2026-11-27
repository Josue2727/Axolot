//! ControllerHandle: `GamepadManager` (gilrs) + `DualSenseManager` (hidapi)
//! mit Poll-Threads → UiEvents; `active_controller_state()` für die Session.
//!
//! Beide Manager sind optional: schlägt gilrs/hidapi fehl (kein Gerät/
//! Treiber), läuft die UI ohne den jeweiligen Teil weiter.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use chiaki_core::controller::ControllerState;
use chiaki_input::{combine_states, DualSenseManager, GamepadManager};

use super::events::{UiEvent, UiEventSender};

#[derive(Clone)]
pub struct ControllerHandle {
    gamepad: Arc<Mutex<Option<GamepadManager>>>,
    dualsense: Arc<Mutex<Option<DualSenseManager>>>,
    stop: Arc<AtomicBool>,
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
