// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Diagnóstico del modo mando: qué manda de verdad el mando del PC mientras se juega.
//!
//! Cada [`PERIODO`] con movimiento deja una línea en el log con el máximo de cada palanca y
//! gatillo y cuántos estados salieron hacia la PS5. Además mira si Windows recibió ratón o
//! teclado a la vez: algunos perfiles del 8BitDo convierten una palanca en ratón o teclas, y
//! eso no llega a la PS5. Así se ajusta el modo mando sin pedir pruebas al jugador.

use std::time::{Duration, Instant};

use chiaki_core::controller::ControllerState;

/// Cada cuánto se resume (solo si hubo movimiento).
pub const PERIODO: Duration = Duration::from_secs(10);
/// Palanca por debajo de esto (≈9 %): quieta.
const QUIETA: u16 = 3_000;

/// Ratón y teclado de Windows en un instante.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Entrada {
    pub cursor: (i32, i32),
    /// `GetLastInputInfo`: cambia con teclado o ratón (los mandos XInput no lo tocan).
    pub ultima: u32,
}

impl Entrada {
    pub fn leer() -> Self {
        use windows::Win32::Foundation::POINT;
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
        use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
        let mut p = POINT::default();
        let mut info = LASTINPUTINFO {
            cbSize: size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        // SAFETY: punteros a variables locales válidas durante la llamada.
        unsafe {
            let _ = GetCursorPos(&mut p);
            let _ = GetLastInputInfo(&mut info);
        }
        Entrada {
            cursor: (p.x, p.y),
            ultima: info.dwTime,
        }
    }
}

/// Acumula un periodo de juego.
#[derive(Default)]
pub struct Diagnostico {
    desde: Option<Instant>,
    /// |izq X|, |izq Y|, |der X|, |der Y|.
    max: [u16; 4],
    gatillos: (u8, u8),
    botones: u32,
    cambios: u32,
    enviados: u32,
    anterior: Option<ControllerState>,
    entrada: Option<Entrada>,
    raton_px: u64,
    teclado_raton: u32,
}

/// 0..32768 → 0..100 %.
fn pct(v: u16) -> u32 {
    (u32::from(v) * 100 + 16_383) / 32_767
}

impl Diagnostico {
    /// Una vuelta del hilo del mando: `estado` es lo que va a la PS5 y `enviado` si salió en
    /// esta vuelta. Devuelve la línea del log al cerrar un periodo con movimiento.
    pub fn anotar(
        &mut self,
        estado: &ControllerState,
        enviado: bool,
        entrada: Entrada,
        ahora: Instant,
    ) -> Option<String> {
        let desde = *self.desde.get_or_insert(ahora);
        let ejes = [estado.left_x, estado.left_y, estado.right_x, estado.right_y];
        for (m, v) in self.max.iter_mut().zip(ejes) {
            *m = (*m).max(v.unsigned_abs());
        }
        self.gatillos = (
            self.gatillos.0.max(estado.l2_state),
            self.gatillos.1.max(estado.r2_state),
        );
        self.botones |= estado.buttons;
        if self.anterior.is_some_and(|a| a != *estado) {
            self.cambios += 1;
        }
        self.anterior = Some(*estado);
        self.enviados += u32::from(enviado);
        if let Some(previa) = self.entrada {
            let dx = entrada.cursor.0.abs_diff(previa.cursor.0);
            let dy = entrada.cursor.1.abs_diff(previa.cursor.1);
            self.raton_px += u64::from(dx) + u64::from(dy);
            self.teclado_raton += u32::from(entrada.ultima != previa.ultima);
        }
        self.entrada = Some(entrada);

        let pasado = ahora.duration_since(desde);
        if pasado < PERIODO {
            return None;
        }
        let hubo = self.max.iter().any(|&m| m > QUIETA)
            || self.gatillos.0 > 40
            || self.gatillos.1 > 40
            || self.botones != 0
            || self.teclado_raton > 0;
        let linea = hubo.then(|| {
            let [lx, ly, rx, ry] = self.max.map(pct);
            format!(
                "{:.0} s: left X {lx}% Y {ly}% · right X {rx}% Y {ry}% · L2 {} R2 {} · buttons {:#x} \
                 · {} changes, {} sends · mouse {} px, keyboard/mouse {} times",
                pasado.as_secs_f32(),
                self.gatillos.0,
                self.gatillos.1,
                self.botones,
                self.cambios,
                self.enviados,
                self.raton_px,
                self.teclado_raton,
            )
        });
        // Nuevo periodo; la última lectura de ratón/teclado sirve de referencia.
        let entrada = self.entrada;
        *self = Diagnostico {
            entrada,
            ..Default::default()
        };
        linea
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn estado(lx: i16, ly: i16, rx: i16, ry: i16) -> ControllerState {
        ControllerState {
            left_x: lx,
            left_y: ly,
            right_x: rx,
            right_y: ry,
            ..ControllerState::default()
        }
    }

    #[test]
    fn resume_cuanto_llega_cada_palanca() {
        let mut d = Diagnostico::default();
        let t0 = Instant::now();
        let quieta = Entrada::default();
        assert_eq!(d.anotar(&estado(0, 0, 0, 0), false, quieta, t0), None);
        assert_eq!(
            d.anotar(
                &estado(0, -32768, 4600, -300),
                true,
                quieta,
                t0 + PERIODO / 2
            ),
            None
        );
        let l = d
            .anotar(&estado(0, 0, 0, 0), true, quieta, t0 + PERIODO)
            .expect("hubo movimiento");
        assert!(l.contains("left X 0% Y 100%"), "{l}");
        assert!(l.contains("right X 14% Y 1%"), "{l}");
        assert!(l.contains("2 changes, 2 sends"), "{l}");
        assert!(l.contains("mouse 0 px, keyboard/mouse 0 times"), "{l}");
    }

    #[test]
    fn sin_movimiento_no_escribe_nada() {
        let mut d = Diagnostico::default();
        let t0 = Instant::now();
        let e = Entrada::default();
        d.anotar(&estado(500, -800, 0, 0), false, e, t0);
        assert_eq!(d.anotar(&estado(0, 0, 0, 0), false, e, t0 + PERIODO), None);
    }

    #[test]
    fn detecta_raton_o_teclado_del_mando() {
        let mut d = Diagnostico::default();
        let t0 = Instant::now();
        let quieto = estado(0, 0, 0, 0);
        d.anotar(&quieto, false, Entrada::default(), t0);
        let movido = Entrada {
            cursor: (30, -40),
            ultima: 7,
        };
        let l = d
            .anotar(&quieto, false, movido, t0 + PERIODO)
            .expect("el ratón cuenta como actividad");
        assert!(l.contains("mouse 70 px, keyboard/mouse 1 times"), "{l}");
        // El periodo siguiente mide desde la última lectura.
        assert_eq!(d.anotar(&quieto, false, movido, t0 + PERIODO * 2), None);
    }
}
