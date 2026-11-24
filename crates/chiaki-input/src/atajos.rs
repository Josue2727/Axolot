// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Extra: botones de PS5 que faltan en los mandos Xbox/XInput (8BitDo Ultimate 2, etc.).
//!
//! - **Select** tocado = clic del panel táctil (pulso corto); mantenido = panel pulsado.
//! - **Select + Start** = botón PS (el Home del mando no llega por XInput/WGI y además
//!   abre la Xbox Game Bar).
//! - **Select + Y (△)** = botón Crear.
//! - **Select + RB (R1)** = menú rápido de chiaki (no llega a la PS5); ver [`tomar_menu`].
//! - **Select + LB (L1)** = captura de pantalla de chiaki (no llega a la PS5); ver
//!   [`tomar_captura`].
//!
//! El panel no se pulsa al instante: espera [`ESPERA`] por si es un combo, para no abrir
//! el mapa del juego al ir al menú de la PS5. Los botones usados en un combo quedan
//! «tragados» hasta soltarlos (Start no abre Opciones al soltar Select antes).

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use chiaki_core::controller::{
    ControllerState, BUTTON_L1, BUTTON_OPTIONS, BUTTON_PS, BUTTON_PYRAMID, BUTTON_R1, BUTTON_SHARE,
    BUTTON_TOUCHPAD,
};

/// Cuánto hay que mantener Select para que cuente como panel (si no hubo combo).
pub const ESPERA: Duration = Duration::from_millis(150);
/// Duración del clic del panel cuando Select se toca y se suelta enseguida.
pub const PULSO: Duration = Duration::from_millis(100);

static ACTIVOS: AtomicBool = AtomicBool::new(true);

/// Enciende/apaga los atajos (ajuste `plus/atajos_mando`). Vale en caliente.
pub fn set_activos(v: bool) {
    ACTIVOS.store(v, Ordering::Relaxed);
}

pub fn activos() -> bool {
    ACTIVOS.load(Ordering::Relaxed)
}

/// Select + RB pulsado desde la última consulta.
static MENU: AtomicBool = AtomicBool::new(false);

/// ¿Se pidió el menú rápido con el mando (Select + RB)? Lo consume (un solo lector).
pub fn tomar_menu() -> bool {
    MENU.swap(false, Ordering::Relaxed)
}

/// Select + LB pulsado desde la última consulta.
static CAPTURA: AtomicBool = AtomicBool::new(false);

/// ¿Se pidió una captura de pantalla con el mando (Select + LB)? La consume.
pub fn tomar_captura() -> bool {
    CAPTURA.swap(false, Ordering::Relaxed)
}

/// Estado de los atajos de un mando.
#[derive(Debug, Clone, Copy, Default)]
pub struct Atajos {
    crudo: ControllerState,
    select_desde: Option<Instant>,
    combo: bool,
    tragados: u32,
    pulso_hasta: Option<Instant>,
}

impl Atajos {
    /// Nuevo estado leído del mando → estado para la PS5.
    pub fn procesar(&mut self, crudo: ControllerState, ahora: Instant) -> ControllerState {
        self.crudo = crudo;
        self.calcular(ahora)
    }

    /// ¿Hace falta recalcular aunque el mando no cambie (temporizador del panel)?
    pub fn pendiente(&self) -> bool {
        (self.select_desde.is_some() && !self.combo) || self.pulso_hasta.is_some()
    }

    pub fn calcular(&mut self, ahora: Instant) -> ControllerState {
        let mut s = self.crudo;
        let b = s.buttons;
        let select = b & BUTTON_SHARE != 0;
        s.buttons &= !BUTTON_SHARE;
        // Lo tragado deja de estarlo al soltarlo.
        self.tragados &= b;
        if select {
            let desde = *self.select_desde.get_or_insert(ahora);
            if b & BUTTON_OPTIONS != 0 {
                self.tragados |= BUTTON_OPTIONS;
                self.combo = true;
                s.buttons |= BUTTON_PS;
            } else if b & BUTTON_PYRAMID != 0 {
                self.tragados |= BUTTON_PYRAMID;
                self.combo = true;
                s.buttons |= BUTTON_SHARE;
            } else if b & BUTTON_R1 != 0 {
                // Una vez por pulsación: RB queda tragado hasta soltarlo.
                if self.tragados & BUTTON_R1 == 0 {
                    MENU.store(true, Ordering::Relaxed);
                }
                self.tragados |= BUTTON_R1;
                self.combo = true;
            } else if b & BUTTON_L1 != 0 {
                if self.tragados & BUTTON_L1 == 0 {
                    CAPTURA.store(true, Ordering::Relaxed);
                }
                self.tragados |= BUTTON_L1;
                self.combo = true;
            } else if !self.combo && ahora.duration_since(desde) >= ESPERA {
                s.buttons |= BUTTON_TOUCHPAD;
            }
        } else {
            let tocado = self
                .select_desde
                .take()
                .is_some_and(|desde| ahora.duration_since(desde) < ESPERA);
            if tocado && !self.combo {
                self.pulso_hasta = Some(ahora + PULSO);
            }
            self.combo = false;
            match self.pulso_hasta {
                Some(t) if ahora < t => s.buttons |= BUTTON_TOUCHPAD,
                _ => self.pulso_hasta = None,
            }
        }
        s.buttons &= !self.tragados;
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn con(buttons: u32) -> ControllerState {
        ControllerState {
            buttons,
            ..Default::default()
        }
    }

    fn ms(t0: Instant, n: u64) -> Instant {
        t0 + Duration::from_millis(n)
    }

    #[test]
    fn select_tocado_es_un_clic_del_panel() {
        let mut a = Atajos::default();
        let t0 = Instant::now();
        assert_eq!(a.procesar(con(BUTTON_SHARE), t0).buttons, 0);
        assert!(a.pendiente());
        // Se suelta a los 60 ms: clic de 100 ms.
        assert_eq!(a.procesar(con(0), ms(t0, 60)).buttons, BUTTON_TOUCHPAD);
        assert_eq!(a.calcular(ms(t0, 120)).buttons, BUTTON_TOUCHPAD);
        assert_eq!(a.calcular(ms(t0, 170)).buttons, 0);
        assert!(!a.pendiente());
    }

    #[test]
    fn select_mantenido_mantiene_el_panel() {
        let mut a = Atajos::default();
        let t0 = Instant::now();
        a.procesar(con(BUTTON_SHARE), t0);
        assert_eq!(a.calcular(ms(t0, 100)).buttons, 0);
        assert_eq!(a.calcular(ms(t0, 200)).buttons, BUTTON_TOUCHPAD);
        assert_eq!(a.calcular(ms(t0, 900)).buttons, BUTTON_TOUCHPAD);
        // Al soltar tras mantener: sin pulso extra.
        assert_eq!(a.procesar(con(0), ms(t0, 950)).buttons, 0);
        assert!(!a.pendiente());
    }

    #[test]
    fn select_start_es_ps_sin_tocar_el_panel_ni_opciones() {
        let mut a = Atajos::default();
        let t0 = Instant::now();
        a.procesar(con(BUTTON_SHARE), t0);
        let s = a.procesar(con(BUTTON_SHARE | BUTTON_OPTIONS), ms(t0, 50));
        assert_eq!(s.buttons, BUTTON_PS);
        assert_eq!(a.calcular(ms(t0, 400)).buttons, BUTTON_PS);
        // Suelta Select antes que Start: ni PS ni Opciones ni panel.
        assert_eq!(a.procesar(con(BUTTON_OPTIONS), ms(t0, 500)).buttons, 0);
        assert_eq!(a.procesar(con(0), ms(t0, 550)).buttons, 0);
        // Start solo vuelve a ser Opciones.
        assert_eq!(
            a.procesar(con(BUTTON_OPTIONS), ms(t0, 900)).buttons,
            BUTTON_OPTIONS
        );
    }

    #[test]
    fn select_y_es_crear() {
        let mut a = Atajos::default();
        let t0 = Instant::now();
        a.procesar(con(BUTTON_SHARE), t0);
        let s = a.procesar(con(BUTTON_SHARE | BUTTON_PYRAMID), ms(t0, 40));
        assert_eq!(s.buttons, BUTTON_SHARE);
        assert_eq!(a.procesar(con(0), ms(t0, 300)).buttons, 0);
    }

    #[test]
    fn select_rb_pide_el_menu_una_vez() {
        let mut a = Atajos::default();
        let t0 = Instant::now();
        let _ = tomar_menu();
        a.procesar(con(BUTTON_SHARE), t0);
        let s = a.procesar(con(BUTTON_SHARE | BUTTON_R1), ms(t0, 30));
        assert_eq!(s.buttons, 0, "ni RB ni panel llegan a la PS5");
        assert!(tomar_menu());
        // Mantenerlo no lo repite, y RB sigue tragado al soltar Select.
        a.calcular(ms(t0, 400));
        assert!(!tomar_menu());
        assert_eq!(a.procesar(con(BUTTON_R1), ms(t0, 450)).buttons, 0);
        assert_eq!(a.procesar(con(0), ms(t0, 500)).buttons, 0);
        assert_eq!(a.procesar(con(BUTTON_R1), ms(t0, 600)).buttons, BUTTON_R1);
        assert!(!tomar_menu());
    }

    #[test]
    fn select_lb_pide_una_captura() {
        let mut a = Atajos::default();
        let t0 = Instant::now();
        let _ = tomar_captura();
        a.procesar(con(BUTTON_SHARE), t0);
        let s = a.procesar(con(BUTTON_SHARE | BUTTON_L1), ms(t0, 20));
        assert_eq!(s.buttons, 0, "ni LB ni panel llegan a la PS5");
        assert!(tomar_captura());
        a.calcular(ms(t0, 300));
        assert!(!tomar_captura(), "mantener no repite");
        // Sin Select, LB es LB.
        a.procesar(con(0), ms(t0, 400));
        assert_eq!(a.procesar(con(BUTTON_L1), ms(t0, 500)).buttons, BUTTON_L1);
        assert!(!tomar_captura());
    }

    #[test]
    fn el_resto_pasa_igual() {
        let mut a = Atajos::default();
        let s = ControllerState {
            buttons: BUTTON_OPTIONS | BUTTON_PYRAMID,
            l2_state: 200,
            left_x: -1234,
            ..Default::default()
        };
        assert_eq!(a.procesar(s, Instant::now()), s);
    }
}
