//! Extra: moverse por Axolot con el mando, fuera del stream.
//!
//! Cada cambio de botones llega como `GamepadEvent::StateUpdated`; aquí se miran solo los
//! botones que se acaban de apretar (y el stick izquierdo al cruzar la mitad) y se traducen a
//! [`Accion`]es. El shell las convierte en teclas: la cruceta y el stick son las flechas (que
//! mueven el foco), ✕ es Enter, ○ es Esc. △ abre las opciones de lo elegido y L1/R1 cambian de
//! sección. En el stream no se usa: ahí el mando es de la consola.

use std::collections::HashMap;

use chiaki_core::controller::{
    ControllerState, BUTTON_CROSS, BUTTON_DPAD_DOWN, BUTTON_DPAD_LEFT, BUTTON_DPAD_RIGHT,
    BUTTON_DPAD_UP, BUTTON_L1, BUTTON_MOON, BUTTON_PYRAMID, BUTTON_R1,
};
use chiaki_input::{DeviceId, GamepadEvent};

/// Qué pidió el mando.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accion {
    Arriba,
    Abajo,
    Izquierda,
    Derecha,
    /// ✕ (A en Xbox).
    Aceptar,
    /// ○ (B en Xbox).
    Atras,
    /// △ (Y en Xbox).
    Opciones,
    /// L1 (LB).
    Anterior,
    /// R1 (RB).
    Siguiente,
}

impl Accion {
    /// La tecla que hace lo mismo, si hay una.
    pub fn tecla(self) -> Option<&'static str> {
        Some(match self {
            Accion::Arriba => "up",
            Accion::Abajo => "down",
            Accion::Izquierda => "left",
            Accion::Derecha => "right",
            Accion::Aceptar => "enter",
            Accion::Atras => "escape",
            Accion::Opciones | Accion::Anterior | Accion::Siguiente => return None,
        })
    }
}

/// Hace como si se apretara y soltara `tecla` en la ventana de Axolot. En Windows se manda a la
/// propia ventana (`PostMessageW`, nunca a otra aplicación), así gpui recibe la bajada y la
/// subida: los botones se activan al soltar Enter. Devuelve `false` si no se pudo.
#[cfg(windows)]
pub fn enviar_tecla(window: &mut gpui::Window, _cx: &mut gpui::App, tecla: &str) -> bool {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        MapVirtualKeyW, MAPVK_VK_TO_VSC, VIRTUAL_KEY, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN,
        VK_RIGHT, VK_UP,
    };
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_KEYDOWN, WM_KEYUP};
    use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let (vk, extendida): (VIRTUAL_KEY, bool) = match tecla {
        "up" => (VK_UP, true),
        "down" => (VK_DOWN, true),
        "left" => (VK_LEFT, true),
        "right" => (VK_RIGHT, true),
        "enter" => (VK_RETURN, false),
        "escape" => (VK_ESCAPE, false),
        _ => return false,
    };
    let Ok(handle) = window.window_handle() else {
        return false;
    };
    let RawWindowHandle::Win32(h) = handle.as_raw() else {
        return false;
    };
    let hwnd = HWND(h.hwnd.get() as *mut core::ffi::c_void);
    // lParam de WM_KEYDOWN/UP: repeticiones (1), código de escaneo, tecla extendida y, al
    // soltar, «estaba abajo» y «se soltó».
    let escaneo = unsafe { MapVirtualKeyW(u32::from(vk.0), MAPVK_VK_TO_VSC) } & 0xFF;
    let base = 1 | (escaneo << 16) | if extendida { 1 << 24 } else { 0 };
    let arriba = base | (1 << 30) | (1 << 31);
    unsafe {
        PostMessageW(
            hwnd,
            WM_KEYDOWN,
            WPARAM(usize::from(vk.0)),
            LPARAM(base as isize),
        )
        .is_ok()
            && PostMessageW(
                hwnd,
                WM_KEYUP,
                WPARAM(usize::from(vk.0)),
                LPARAM(arriba as isize),
            )
            .is_ok()
    }
}

/// Linux: por ahora, solo la bajada de la tecla dentro de gpui (las flechas y Esc andan; Enter no
/// activa botones, que esperan a que se suelte).
#[cfg(not(windows))]
pub fn enviar_tecla(window: &mut gpui::Window, cx: &mut gpui::App, tecla: &str) -> bool {
    match gpui::Keystroke::parse(tecla) {
        Ok(k) => {
            window.dispatch_keystroke(k, cx);
            true
        }
        Err(_) => false,
    }
}

/// Lo que vale el stick para contar como una flecha (de 32 767).
const UMBRAL_STICK: i16 = 16_000;

/// Hacia dónde apunta el stick izquierdo (o `None` en el centro).
fn direccion_stick(s: &ControllerState) -> Option<Accion> {
    let (x, y) = (s.left_x, s.left_y);
    if x.unsigned_abs() < UMBRAL_STICK as u16 && y.unsigned_abs() < UMBRAL_STICK as u16 {
        return None;
    }
    Some(if x.unsigned_abs() >= y.unsigned_abs() {
        if x < 0 {
            Accion::Izquierda
        } else {
            Accion::Derecha
        }
    } else if y < 0 {
        // Igual que SDL: arriba es negativo.
        Accion::Arriba
    } else {
        Accion::Abajo
    })
}

const BOTONES: [(u32, Accion); 9] = [
    (BUTTON_DPAD_UP, Accion::Arriba),
    (BUTTON_DPAD_DOWN, Accion::Abajo),
    (BUTTON_DPAD_LEFT, Accion::Izquierda),
    (BUTTON_DPAD_RIGHT, Accion::Derecha),
    (BUTTON_CROSS, Accion::Aceptar),
    (BUTTON_MOON, Accion::Atras),
    (BUTTON_PYRAMID, Accion::Opciones),
    (BUTTON_L1, Accion::Anterior),
    (BUTTON_R1, Accion::Siguiente),
];

#[derive(Default, Clone)]
struct Antes {
    botones: u32,
    stick: Option<Accion>,
}

/// Lo que tenía apretado cada mando la última vez.
#[derive(Default)]
pub struct Mando {
    antes: HashMap<DeviceId, Antes>,
}

impl Mando {
    /// Las acciones que pide este evento (solo lo recién apretado).
    pub fn procesar(&mut self, evento: &GamepadEvent) -> Vec<Accion> {
        match evento {
            GamepadEvent::Connected { device, state, .. } => {
                // Lo que ya estaba apretado al conectar no cuenta.
                self.antes.insert(
                    device.clone(),
                    Antes {
                        botones: state.buttons,
                        stick: direccion_stick(state),
                    },
                );
                Vec::new()
            }
            GamepadEvent::Disconnected(device) => {
                self.antes.remove(device);
                Vec::new()
            }
            GamepadEvent::StateUpdated { device, state } => {
                let antes = self.antes.entry(device.clone()).or_default();
                let nuevos = state.buttons & !antes.botones;
                let mut acciones: Vec<Accion> = BOTONES
                    .iter()
                    .filter(|(b, _)| nuevos & b != 0)
                    .map(|(_, a)| *a)
                    .collect();
                let stick = direccion_stick(state);
                if let Some(a) = stick.filter(|a| Some(*a) != antes.stick) {
                    acciones.push(a);
                }
                antes.botones = state.buttons;
                antes.stick = stick;
                acciones
            }
            GamepadEvent::MicButtonPush(_) => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn estado(botones: u32, x: i16, y: i16) -> ControllerState {
        ControllerState {
            buttons: botones,
            left_x: x,
            left_y: y,
            ..Default::default()
        }
    }

    fn actualizar(m: &mut Mando, botones: u32, x: i16, y: i16) -> Vec<Accion> {
        m.procesar(&GamepadEvent::StateUpdated {
            device: DeviceId::Gilrs(1),
            state: estado(botones, x, y),
        })
    }

    #[test]
    fn solo_cuenta_lo_recien_apretado() {
        let mut m = Mando::default();
        assert_eq!(actualizar(&mut m, BUTTON_CROSS, 0, 0), [Accion::Aceptar]);
        // Sigue apretado: nada nuevo.
        assert!(actualizar(&mut m, BUTTON_CROSS, 0, 0).is_empty());
        assert_eq!(
            actualizar(&mut m, BUTTON_CROSS | BUTTON_DPAD_DOWN, 0, 0),
            [Accion::Abajo]
        );
        assert!(actualizar(&mut m, 0, 0, 0).is_empty());
        assert_eq!(
            actualizar(&mut m, BUTTON_L1 | BUTTON_MOON, 0, 0),
            [Accion::Atras, Accion::Anterior]
        );
    }

    #[test]
    fn el_stick_es_una_flecha_al_cruzar_la_mitad() {
        let mut m = Mando::default();
        assert!(actualizar(&mut m, 0, 8_000, 0).is_empty());
        assert_eq!(actualizar(&mut m, 0, 20_000, 0), [Accion::Derecha]);
        assert!(actualizar(&mut m, 0, 30_000, 2_000).is_empty());
        assert!(actualizar(&mut m, 0, 0, 0).is_empty());
        assert_eq!(actualizar(&mut m, 0, 0, -20_000), [Accion::Arriba]);
        assert_eq!(actualizar(&mut m, 0, -30_000, 1_000), [Accion::Izquierda]);
    }

    #[test]
    fn al_conectar_no_cuenta_lo_que_ya_estaba() {
        let mut m = Mando::default();
        let device = DeviceId::Gilrs(1);
        let info = chiaki_input::GamepadDeviceInfo::from_vid_pid(None, None);
        m.procesar(&GamepadEvent::Connected {
            device,
            info,
            state: estado(BUTTON_CROSS, 0, 0),
        });
        assert!(actualizar(&mut m, BUTTON_CROSS, 0, 0).is_empty());
    }

    #[test]
    fn las_teclas() {
        assert_eq!(Accion::Aceptar.tecla(), Some("enter"));
        assert_eq!(Accion::Atras.tecla(), Some("escape"));
        assert_eq!(Accion::Opciones.tecla(), None);
    }
}
