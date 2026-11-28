// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Jugar con el teclado en el visor de capturadora (Ajustes → Extras → Control → «Teclado de la
//! PC con la capturadora»). Usa las mismas teclas que Remote Play (`keymap/*`, Ajustes →
//! Controles) y el resultado sale a la PS5 por la sesión de [`crate::mando`], junto con el
//! mando.
//!
//! Con el menú rápido cerrado, una tecla del mapa va a la PS5 aunque sea también un atajo del
//! visor (por ejemplo `=` y `-` del volumen). Tab, F1–F12 y las combinaciones con Ctrl o Alt
//! siguen siendo del visor, para no quedarse sin menú ni sin pantalla completa.

use std::collections::HashSet;

use chiaki_core::controller::ControllerState;
use chiaki_input::{ButtonOrAxis, Key, KeyboardMapper};

/// Teclas apretadas y su traducción a botones de la PS5.
pub struct Teclado {
    mapa: KeyboardMapper,
    /// Teclas que tienen un botón asignado.
    usadas: HashSet<Key>,
    apretadas: HashSet<Key>,
}

impl Teclado {
    /// Con el mapa de teclas de los ajustes (el de Remote Play).
    pub fn desde_ajustes(s: &chiaki_settings::Settings) -> Teclado {
        Teclado::con_mapa(s.controller_mapping())
    }

    /// `mapa`: (botón en código `ext`, nombre de la tecla como en `keymap/*`).
    pub fn con_mapa(mapa: Vec<(u32, String)>) -> Teclado {
        // El mapa de entrada de chiaki ya viene en `default()`: se vacía para que una tecla
        // reasignada en Ajustes no siga valiendo también la de antes.
        let mut t = Teclado {
            mapa: KeyboardMapper::default(),
            usadas: HashSet::new(),
            apretadas: HashSet::new(),
        };
        t.mapa.clear();
        for (boton, nombre) in mapa {
            // Extra: sin tecla (se borró en «Configurar controles…»).
            if nombre.is_empty() {
                continue;
            }
            let (Some(tecla), Some(destino)) =
                (Key::from_qt_name(&nombre), ButtonOrAxis::from_ext(boton))
            else {
                tracing::warn!("capture: keyboard: ignoring '{nombre}' (button {boton})");
                continue;
            };
            t.mapa.set_mapping(tecla, destino);
            t.usadas.insert(tecla);
        }
        t
    }

    /// La tecla (código virtual de Windows) que va a la PS5, si va.
    pub fn para_la_ps5(&self, vk: u16, ctrl: bool, alt: bool) -> Option<Key> {
        if ctrl || alt {
            return None;
        }
        let tecla = tecla_de_vk(vk)?;
        let del_visor = matches!(
            tecla,
            Key::Tab
                | Key::F1
                | Key::F2
                | Key::F3
                | Key::F4
                | Key::F5
                | Key::F6
                | Key::F7
                | Key::F8
                | Key::F9
                | Key::F10
                | Key::F11
                | Key::F12
        );
        (!del_visor && self.usadas.contains(&tecla)).then_some(tecla)
    }

    /// Devuelve si cambió algo.
    pub fn apretar(&mut self, tecla: Key) -> bool {
        self.apretadas.insert(tecla)
    }

    pub fn soltar_vk(&mut self, vk: u16) -> bool {
        tecla_de_vk(vk).is_some_and(|t| self.apretadas.remove(&t))
    }

    /// Al abrir el menú o al perder el foco: nada se queda apretado.
    pub fn soltar_todo(&mut self) -> bool {
        let habia = !self.apretadas.is_empty();
        self.apretadas.clear();
        habia
    }

    pub fn estado(&self) -> ControllerState {
        self.mapa.apply_keyboard_state(&self.apretadas)
    }
}

/// Código virtual de Windows → tecla (los signos, según su posición en un teclado de EE. UU.,
/// como hace Windows con `VK_OEM_*`).
pub fn tecla_de_vk(vk: u16) -> Option<Key> {
    const LETRAS: [Key; 26] = [
        Key::A,
        Key::B,
        Key::C,
        Key::D,
        Key::E,
        Key::F,
        Key::G,
        Key::H,
        Key::I,
        Key::J,
        Key::K,
        Key::L,
        Key::M,
        Key::N,
        Key::O,
        Key::P,
        Key::Q,
        Key::R,
        Key::S,
        Key::T,
        Key::U,
        Key::V,
        Key::W,
        Key::X,
        Key::Y,
        Key::Z,
    ];
    const DIGITOS: [Key; 10] = [
        Key::Num0,
        Key::Num1,
        Key::Num2,
        Key::Num3,
        Key::Num4,
        Key::Num5,
        Key::Num6,
        Key::Num7,
        Key::Num8,
        Key::Num9,
    ];
    const FUNCION: [Key; 12] = [
        Key::F1,
        Key::F2,
        Key::F3,
        Key::F4,
        Key::F5,
        Key::F6,
        Key::F7,
        Key::F8,
        Key::F9,
        Key::F10,
        Key::F11,
        Key::F12,
    ];
    Some(match vk {
        0x41..=0x5A => LETRAS[usize::from(vk - 0x41)],
        0x30..=0x39 => DIGITOS[usize::from(vk - 0x30)],
        // Teclado numérico: los mismos dígitos.
        0x60..=0x69 => DIGITOS[usize::from(vk - 0x60)],
        0x70..=0x7B => FUNCION[usize::from(vk - 0x70)],
        0x25 => Key::Left,
        0x26 => Key::Up,
        0x27 => Key::Right,
        0x28 => Key::Down,
        0x2D => Key::Insert,
        0x2E => Key::Delete,
        0x24 => Key::Home,
        0x23 => Key::End,
        0x21 => Key::PageUp,
        0x22 => Key::PageDown,
        0x0D => Key::Return,
        0x1B => Key::Escape,
        0x08 => Key::Backspace,
        0x09 => Key::Tab,
        0x20 => Key::Space,
        0x10 | 0xA0 | 0xA1 => Key::Shift,
        0x11 | 0xA2 | 0xA3 => Key::Control,
        0x12 | 0xA4 | 0xA5 => Key::Alt,
        0x5B | 0x5C => Key::Meta,
        0xDB => Key::BracketLeft,
        0xDD => Key::BracketRight,
        0xDC => Key::Backslash,
        0xBD | 0x6D => Key::Minus,
        0xBB => Key::Equal,
        0xBC => Key::Comma,
        0xBE => Key::Period,
        0xBF => Key::Slash,
        0xBA => Key::Semicolon,
        0xDE => Key::Quote,
        0xC0 => Key::GraveAccent,
        _ => return None,
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use chiaki_core::controller::{BUTTON_CROSS, BUTTON_DPAD_UP, BUTTON_MOON, BUTTON_PS};

    /// Parte del mapa de entrada de chiaki (`default_keymap` de chiaki-settings).
    fn por_defecto() -> Teclado {
        Teclado::con_mapa(vec![
            (BUTTON_CROSS, "Return".into()),
            (BUTTON_MOON, "Backspace".into()),
            (BUTTON_DPAD_UP, "Up".into()),
            (BUTTON_PS, "Escape".into()),
        ])
    }

    #[test]
    fn una_tecla_reasignada_deja_la_de_antes() {
        let t = Teclado::con_mapa(vec![(BUTTON_CROSS, "Space".into())]);
        assert!(t.para_la_ps5(0x20, false, false).is_some());
        assert_eq!(t.para_la_ps5(0x0D, false, false), None);
    }

    #[test]
    fn teclas_de_windows() {
        assert_eq!(tecla_de_vk(0x41), Some(Key::A));
        assert_eq!(tecla_de_vk(0x5A), Some(Key::Z));
        assert_eq!(tecla_de_vk(0x34), Some(Key::Num4));
        assert_eq!(tecla_de_vk(0x64), Some(Key::Num4));
        assert_eq!(tecla_de_vk(0x7B), Some(Key::F12));
        assert_eq!(tecla_de_vk(0xDC), Some(Key::Backslash));
        assert_eq!(tecla_de_vk(0xFF), None);
    }

    #[test]
    fn botones_con_el_mapa_de_entrada() {
        let mut t = por_defecto();
        // Enter = Cruz, flecha arriba = cruceta, Esc = PS.
        for vk in [0x0D, 0x26, 0x1B] {
            let tecla = t.para_la_ps5(vk, false, false).expect("tecla del mapa");
            assert!(t.apretar(tecla));
        }
        let e = t.estado();
        assert_eq!(
            e.buttons & (BUTTON_CROSS | BUTTON_DPAD_UP | BUTTON_PS),
            BUTTON_CROSS | BUTTON_DPAD_UP | BUTTON_PS
        );
        assert!(t.soltar_vk(0x0D));
        assert_eq!(t.estado().buttons & BUTTON_CROSS, 0);
        assert!(t.soltar_todo());
        assert_eq!(t.estado().buttons, 0);
    }

    #[test]
    fn atajos_del_visor_no_van_a_la_ps5() {
        let mut t = Teclado::con_mapa(vec![
            (BUTTON_CROSS, "Tab".into()),
            (BUTTON_MOON, "F9".into()),
        ]);
        assert_eq!(t.para_la_ps5(0x09, false, false), None);
        assert_eq!(t.para_la_ps5(0x78, false, false), None);
        // Enter con Alt es pantalla completa; con Ctrl, nada para la PS5.
        t = por_defecto();
        assert_eq!(t.para_la_ps5(0x0D, false, true), None);
        assert_eq!(t.para_la_ps5(0x0D, true, false), None);
        // Una tecla sin botón no va.
        assert_eq!(t.para_la_ps5(0x5A, false, false), None);
    }
}
