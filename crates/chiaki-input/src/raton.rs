// SPDX-License-Identifier: AGPL-3.0-only
//! Extra: el mouse como stick (para jugar con mouse y teclado).
//!
//! La consola no sabe de mouse: lo que se mueve se convierte en el stick que corresponde según el
//! perfil, y los botones del mouse en botones del mando. Esto es la parte de cálculo (igual en
//! todos los sistemas); leer el mouse sin que el puntero se escape es cosa de `raton_win`.
//!
//! - **A pie**: la velocidad del mouse mueve el stick derecho (la cámara). Mover rápido = el stick
//!   más a fondo; quieto = el stick al centro.
//! - **Conducir**: el mouse a los lados es un volante en el stick izquierdo: queda girado mientras
//!   no se lo devuelva y vuelve solo al centro de a poco.
//!
//! Los juegos tienen una zona muerta en el stick: un movimiento chico del mouse no haría nada.
//! Por eso la salida arranca en [`ARRANQUE`] (lo que los juegos ya notan) en vez de en cero.

use std::time::Duration;

use chiaki_core::controller::{BUTTON_L1, BUTTON_R1, BUTTON_R3, ControllerState};

/// Botones del mouse (bits de [`Raton::paso`]).
pub mod boton {
    pub const IZQUIERDO: u8 = 1;
    pub const DERECHO: u8 = 1 << 1;
    pub const MEDIO: u8 = 1 << 2;
    /// El de atrás (X1).
    pub const ATRAS: u8 = 1 << 3;
    /// El de adelante (X2).
    pub const ADELANTE: u8 = 1 << 4;
}

/// Cuentas del mouse por segundo que llevan el stick a fondo con sensibilidad 1 (unos 2 cm/s
/// con un mouse de 800 DPI: un giro de cámara cómodo).
pub const CUENTAS_A_FONDO: f32 = 1500.0;
/// Cuentas a un lado que llevan el volante a fondo con sensibilidad 1 (unos 2,5 cm a 800 DPI).
pub const CUENTAS_VOLANTE: f32 = 800.0;
/// Cuánto tarda el volante en volver solo a la mitad.
pub const VUELTA_VOLANTE: Duration = Duration::from_millis(700);
/// Dónde empieza la salida: la zona muerta típica de los juegos.
pub const ARRANQUE: f32 = 0.12;
/// Por debajo de esto el stick queda al centro (para que el suavizado no deje la cámara girando
/// sola mucho rato).
pub const QUIETO: f32 = 0.02;
pub const SENSIBILIDAD_MIN: f64 = 0.2;
pub const SENSIBILIDAD_MAX: f64 = 4.0;
pub const SUAVIZADO_MAX: f64 = 0.8;
/// El suavizado se cuenta por pasos de este largo (el del envío del mando): así da lo mismo cada
/// cuánto se llame a [`Raton::paso`].
const PASO_SUAVIZADO: f32 = 4.0;

/// Qué hace el mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Perfil {
    #[default]
    Apagado,
    /// Cámara con el stick derecho.
    APie,
    /// Volante con el stick izquierdo.
    Conducir,
}

impl Perfil {
    pub const TODOS: [Perfil; 3] = [Perfil::Apagado, Perfil::APie, Perfil::Conducir];

    /// Lo que se guarda en los ajustes (`plus/raton_perfil`).
    pub fn clave(self) -> &'static str {
        match self {
            Perfil::Apagado => "",
            Perfil::APie => "pie",
            Perfil::Conducir => "conducir",
        }
    }

    /// Lo guardado en los ajustes (cualquier otra cosa = apagado).
    pub fn de_clave(s: &str) -> Perfil {
        match s.trim() {
            "pie" => Perfil::APie,
            "conducir" => Perfil::Conducir,
            _ => Perfil::Apagado,
        }
    }

    /// El siguiente (o el anterior), dando la vuelta.
    pub fn otro(self, siguiente: bool) -> Perfil {
        let n = Self::TODOS.len();
        let i = Self::TODOS.iter().position(|p| *p == self).unwrap_or(0);
        Self::TODOS[if siguiente { (i + 1) % n } else { (i + n - 1) % n }]
    }
}

/// Ajustes del mouse (Ajustes › Control › Mouse).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ajustes {
    pub perfil: Perfil,
    /// Multiplica el movimiento ([`SENSIBILIDAD_MIN`] a [`SENSIBILIDAD_MAX`]).
    pub sensibilidad: f32,
    /// 0 = sin suavizar; hasta [`SUAVIZADO_MAX`]: el stick sigue al mouse más despacio.
    pub suavizado: f32,
    /// Mouse arriba = mirar abajo (como algunos juegos de avión).
    pub invertir_y: bool,
}

impl Default for Ajustes {
    fn default() -> Self {
        Ajustes {
            perfil: Perfil::Apagado,
            sensibilidad: 1.0,
            suavizado: 0.3,
            invertir_y: false,
        }
    }
}

impl Ajustes {
    /// Con los valores fuera de rango llevados al rango.
    pub fn nuevos(perfil: Perfil, sensibilidad: f64, suavizado: f64, invertir_y: bool) -> Ajustes {
        let sensibilidad = if sensibilidad.is_finite() {
            sensibilidad.clamp(SENSIBILIDAD_MIN, SENSIBILIDAD_MAX)
        } else {
            1.0
        };
        let suavizado = if suavizado.is_finite() {
            suavizado.clamp(0.0, SUAVIZADO_MAX)
        } else {
            0.3
        };
        Ajustes {
            perfil,
            sensibilidad: sensibilidad as f32,
            suavizado: suavizado as f32,
            invertir_y,
        }
    }
}

/// El mouse convertido en stick. Se le pasa lo que se movió desde la vez anterior.
#[derive(Debug, Clone, Default)]
pub struct Raton {
    ajustes: Ajustes,
    /// Lo que pide el mouse ya suavizado (-1 a 1 en cada eje).
    x: f32,
    y: f32,
    /// La posición del volante (perfil Conducir, -1 a 1).
    volante: f32,
}

impl Raton {
    pub fn new(ajustes: Ajustes) -> Raton {
        Raton {
            ajustes,
            ..Raton::default()
        }
    }

    pub fn ajustes(&self) -> Ajustes {
        self.ajustes
    }

    /// Ajustes nuevos (al cambiar de perfil, el stick vuelve al centro).
    pub fn cambiar(&mut self, ajustes: Ajustes) {
        if ajustes.perfil != self.ajustes.perfil {
            self.soltar();
        }
        self.ajustes = ajustes;
    }

    /// Todo al centro (al soltar el mouse o abrir el menú).
    pub fn soltar(&mut self) {
        self.x = 0.0;
        self.y = 0.0;
        self.volante = 0.0;
    }

    /// `dx`/`dy`: cuentas que se movió el mouse (derecha y abajo positivos) en `dt`; `botones`:
    /// los apretados ([`boton`]). Devuelve lo que se manda a la consola.
    pub fn paso(&mut self, dx: i32, dy: i32, botones: u8, dt: Duration) -> ControllerState {
        let mut e = ControllerState::default();
        let perfil = self.ajustes.perfil;
        if perfil == Perfil::Apagado {
            self.soltar();
            return e;
        }
        let ms = (dt.as_secs_f32() * 1000.0).clamp(0.5, 100.0);
        // El suavizado: lo que queda del valor anterior en este paso.
        let queda = self.ajustes.suavizado.powf(ms / PASO_SUAVIZADO);
        let sens = self.ajustes.sensibilidad;
        match perfil {
            Perfil::Apagado => {}
            Perfil::APie => {
                let por_seg = 1000.0 / ms;
                let mut tx = dx as f32 * por_seg * sens / CUENTAS_A_FONDO;
                let mut ty = dy as f32 * por_seg * sens / CUENTAS_A_FONDO;
                if self.ajustes.invertir_y {
                    ty = -ty;
                }
                // Hacia el círculo: el stick no pasa de 1 en diagonal.
                let m = (tx * tx + ty * ty).sqrt();
                if m > 1.0 {
                    tx /= m;
                    ty /= m;
                }
                self.x = self.x * queda + tx * (1.0 - queda);
                self.y = self.y * queda + ty * (1.0 - queda);
                let (sx, sy) = con_arranque(self.x, self.y);
                e.right_x = a_eje(sx);
                e.right_y = a_eje(sy);
            }
            Perfil::Conducir => {
                // El resorte que devuelve el volante, y lo que se movió.
                let vuelta = 0.5f32.powf(ms / VUELTA_VOLANTE.as_millis() as f32);
                self.volante = (self.volante * vuelta + dx as f32 * sens / CUENTAS_VOLANTE)
                    .clamp(-1.0, 1.0);
                self.x = self.x * queda + self.volante * (1.0 - queda);
                self.y = 0.0;
                let (sx, _) = con_arranque(self.x, 0.0);
                e.left_x = a_eje(sx);
            }
        }
        if botones & boton::IZQUIERDO != 0 {
            e.r2_state = 0xff;
        }
        if botones & boton::DERECHO != 0 {
            e.l2_state = 0xff;
        }
        // Los mismos en los dos perfiles: izquierdo R2 y derecho L2 (disparar y apuntar, o
        // acelerar y frenar), medio R3, los de costado L1 y R1.
        if botones & boton::MEDIO != 0 {
            e.buttons |= BUTTON_R3;
        }
        if botones & boton::ATRAS != 0 {
            e.buttons |= BUTTON_L1;
        }
        if botones & boton::ADELANTE != 0 {
            e.buttons |= BUTTON_R1;
        }
        e
    }
}

/// La salida desde [`ARRANQUE`] hasta 1 (en la misma dirección); al centro por debajo de
/// [`QUIETO`].
fn con_arranque(x: f32, y: f32) -> (f32, f32) {
    let m = (x * x + y * y).sqrt();
    if m < QUIETO {
        return (0.0, 0.0);
    }
    let fuera = ARRANQUE + (1.0 - ARRANQUE) * m.min(1.0);
    (x / m * fuera, y / m * fuera)
}

fn a_eje(v: f32) -> i16 {
    (v.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16
}

/// ¿Se puede usar el mouse como stick en este sistema? (Por ahora solo en Windows.)
pub const DISPONIBLE: bool = cfg!(windows);

/// La ventana de este proceso que está al frente (`None` si es de otro o fuera de Windows).
pub fn ventana_propia_al_frente() -> Option<isize> {
    #[cfg(windows)]
    {
        crate::raton_win::ventana_propia_al_frente()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// El mouse durante el juego (Remote Play o el visor de capturadora): con un perfil elegido y
/// una ventana donde jugar, el puntero queda encerrado en su centro y lo que se mueve va al
/// stick. Ctrl+Alt+M lo suelta (ver [`EnJuego::alternar_suelto`]).
#[derive(Default)]
pub struct EnJuego {
    #[cfg(windows)]
    captura: Option<crate::raton_win::Captura>,
    /// No se pudo leer el mouse: no se reintenta en cada cuadro (sí al cambiar de perfil).
    fallo: bool,
    raton: Raton,
    /// Ctrl+Alt+M: el mouse queda libre hasta un clic en la imagen o Ctrl+Alt+M otra vez.
    suelto: bool,
    capturado: bool,
    ultimo: Option<std::time::Instant>,
    /// Botones del mouse que estaban apretados al tomarlo (el clic que lo tomó no es R2).
    #[cfg_attr(not(windows), allow(dead_code))]
    tragados: u8,
    /// El perfil del que ya se mostró la ayuda.
    avisado: Option<Perfil>,
}

impl EnJuego {
    /// ¿Hay un perfil elegido?
    pub fn activo(&self) -> bool {
        self.raton.ajustes().perfil != Perfil::Apagado
    }

    /// ¿Está el mouse dentro del juego ahora (puntero encerrado)?
    pub fn capturado(&self) -> bool {
        self.capturado
    }

    pub fn suelto(&self) -> bool {
        self.suelto
    }

    /// Ctrl+Alt+M: suelta el mouse o lo vuelve a tomar. Devuelve si quedó suelto.
    pub fn alternar_suelto(&mut self) -> bool {
        self.suelto = !self.suelto;
        self.suelto
    }

    /// Un clic en la imagen: el mouse vuelve al juego.
    pub fn tomar_de_nuevo(&mut self) {
        self.suelto = false;
    }

    /// Fin del juego: suelta el puntero y para el hilo del mouse.
    pub fn parar(&mut self) {
        #[cfg(windows)]
        {
            self.captura = None;
        }
        self.capturado = false;
        self.raton.soltar();
        self.ultimo = None;
        self.suelto = false;
        self.avisado = None;
    }

    /// Un cuadro. `ventana`: dónde se juega ahora (ya al frente, sin menú ni texto que
    /// escribir); `None` = el mouse queda libre. Devuelve lo que manda el mouse y, si recién se
    /// tomó con un perfil del que todavía no se avisó, ese perfil (para mostrar su ayuda).
    pub fn paso(
        &mut self,
        ajustes: Ajustes,
        ventana: Option<isize>,
        ahora: std::time::Instant,
    ) -> (Option<ControllerState>, Option<Perfil>) {
        if ajustes.perfil != self.raton.ajustes().perfil {
            self.fallo = false;
        }
        self.raton.cambiar(ajustes);
        if ajustes.perfil == Perfil::Apagado {
            if self.capturado || self.ultimo.is_some() {
                self.parar();
            }
            #[cfg(windows)]
            {
                self.captura = None;
            }
            return (None, None);
        }
        let ventana = ventana.filter(|_| !self.suelto);
        let (estado, nuevo) = self.paso_sistema(ventana, ahora);
        let avisar = (nuevo && self.avisado != Some(ajustes.perfil)).then(|| {
            self.avisado = Some(ajustes.perfil);
            ajustes.perfil
        });
        (estado, avisar)
    }

    #[cfg(windows)]
    fn paso_sistema(
        &mut self,
        ventana: Option<isize>,
        ahora: std::time::Instant,
    ) -> (Option<ControllerState>, bool) {
        use crate::raton_win::{centro_de, Captura};
        if self.captura.is_none() && !self.fallo {
            match Captura::iniciar() {
                Ok(c) => self.captura = Some(c),
                Err(e) => {
                    tracing::warn!("mouse: can't be used as a stick: {e}");
                    self.fallo = true;
                }
            }
        }
        let Some(c) = self.captura.as_mut() else {
            return (None, false);
        };
        let Some(centro) = ventana.and_then(centro_de) else {
            c.activar(false);
            c.encerrar(None);
            if self.capturado {
                tracing::info!("mouse: released");
            }
            self.capturado = false;
            self.raton.soltar();
            self.ultimo = None;
            return (None, false);
        };
        c.encerrar(Some(centro));
        c.activar(true);
        let nuevo = !self.capturado;
        let (dx, dy, mut botones) = c.tomar();
        if nuevo {
            tracing::info!("mouse: captured as a stick");
            self.tragados = botones;
        }
        self.tragados &= botones;
        botones &= !self.tragados;
        self.capturado = true;
        let dt = self
            .ultimo
            .map_or(Duration::from_millis(4), |u| ahora.saturating_duration_since(u));
        self.ultimo = Some(ahora);
        // Lo movido antes de tomarlo (camino a la ventana) no cuenta.
        let (dx, dy) = if nuevo { (0, 0) } else { (dx, dy) };
        (Some(self.raton.paso(dx, dy, botones, dt)), nuevo)
    }

    #[cfg(not(windows))]
    fn paso_sistema(
        &mut self,
        _ventana: Option<isize>,
        _ahora: std::time::Instant,
    ) -> (Option<ControllerState>, bool) {
        (None, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASO: Duration = Duration::from_millis(4);

    fn a_pie() -> Raton {
        Raton::new(Ajustes {
            perfil: Perfil::APie,
            suavizado: 0.0,
            ..Ajustes::default()
        })
    }

    #[test]
    fn quieto_es_el_centro() {
        let mut r = a_pie();
        let e = r.paso(0, 0, 0, PASO);
        assert_eq!((e.right_x, e.right_y, e.left_x), (0, 0, 0));
        assert_eq!(e, ControllerState::default());
    }

    #[test]
    fn a_pie_mueve_el_stick_derecho() {
        let mut r = a_pie();
        // 3 cuentas en 4 ms = 750 cuentas/s: la mitad del recorrido, más el arranque.
        let e = r.paso(3, 0, 0, PASO);
        let esperado = (ARRANQUE + (1.0 - ARRANQUE) * 0.5) * f32::from(i16::MAX);
        assert!((f32::from(e.right_x) - esperado).abs() < 2.0, "{}", e.right_x);
        assert_eq!((e.right_y, e.left_x, e.left_y), (0, 0, 0));
        // Mouse arriba = stick arriba (negativo, como la tecla de «arriba»).
        let e = r.paso(0, -3, 0, PASO);
        assert!(e.right_y < 0 && e.right_x == 0);
        // Muy rápido: a fondo, sin pasarse en diagonal.
        let e = r.paso(100, 100, 0, PASO);
        let m = (f32::from(e.right_x).powi(2) + f32::from(e.right_y).powi(2)).sqrt();
        assert!((m - f32::from(i16::MAX)).abs() < 3.0, "{m}");
        // Al parar, el stick vuelve al centro.
        assert_eq!(r.paso(0, 0, 0, PASO).right_x, 0);
    }

    #[test]
    fn invertir_y_y_sensibilidad() {
        let mut r = Raton::new(Ajustes {
            perfil: Perfil::APie,
            suavizado: 0.0,
            invertir_y: true,
            sensibilidad: 2.0,
        });
        let e = r.paso(0, -3, 0, PASO);
        assert!(e.right_y > 0);
        // Con el doble de sensibilidad, 3 cuentas ya van a fondo.
        assert_eq!(e.right_y, i16::MAX);
    }

    #[test]
    fn el_suavizado_va_de_a_poco_sin_depender_del_paso() {
        let ajustes = Ajustes {
            perfil: Perfil::APie,
            suavizado: 0.5,
            ..Ajustes::default()
        };
        let mut r = Raton::new(ajustes);
        let primero = r.paso(6, 0, 0, PASO).right_x;
        let segundo = r.paso(6, 0, 0, PASO).right_x;
        assert!(primero > 0 && segundo > primero && segundo < i16::MAX);
        // Un paso de 8 ms suaviza lo mismo que dos de 4.
        let mut a = Raton::new(ajustes);
        let mut b = Raton::new(ajustes);
        a.paso(6, 0, 0, PASO);
        let dos = a.paso(6, 0, 0, PASO).right_x;
        let uno = b.paso(12, 0, 0, Duration::from_millis(8)).right_x;
        assert!((i32::from(dos) - i32::from(uno)).abs() < 30, "{dos} {uno}");
        // Quieto, se apaga en unos pocos pasos.
        let mut quieto = 0;
        for _ in 0..40 {
            if r.paso(0, 0, 0, PASO).right_x == 0 {
                break;
            }
            quieto += 1;
        }
        assert!(quieto < 20, "{quieto}");
    }

    #[test]
    fn conducir_es_un_volante_que_vuelve_solo() {
        let mut r = Raton::new(Ajustes {
            perfil: Perfil::Conducir,
            suavizado: 0.0,
            ..Ajustes::default()
        });
        let e = r.paso(400, -300, 0, PASO);
        // La mitad del volante, en el stick izquierdo; el movimiento vertical no hace nada.
        assert!(e.left_x > i16::MAX / 2 && e.left_x < i16::MAX);
        assert_eq!((e.left_y, e.right_x, e.right_y), (0, 0, 0));
        // Sin mover el mouse, sigue girado un rato...
        let quieto = r.paso(0, 0, 0, PASO).left_x;
        assert!(quieto > i16::MAX / 2);
        // ...y en unos segundos está al centro.
        let mut e = ControllerState::default();
        for _ in 0..1000 {
            e = r.paso(0, 0, 0, PASO);
        }
        assert_eq!(e.left_x, 0);
        // Más allá del tope no pasa de 1.
        assert_eq!(r.paso(5000, 0, 0, PASO).left_x, i16::MAX);
    }

    #[test]
    fn botones_del_mouse() {
        let mut r = a_pie();
        let e = r.paso(0, 0, boton::IZQUIERDO | boton::DERECHO, PASO);
        assert_eq!((e.r2_state, e.l2_state), (0xff, 0xff));
        let e = r.paso(0, 0, boton::MEDIO | boton::ATRAS | boton::ADELANTE, PASO);
        assert_eq!(e.buttons, BUTTON_R3 | BUTTON_L1 | BUTTON_R1);
        // Apagado no manda nada.
        let mut apagado = Raton::new(Ajustes::default());
        assert_eq!(
            apagado.paso(50, 50, boton::IZQUIERDO, PASO),
            ControllerState::default()
        );
    }

    #[test]
    fn en_juego_apagado_y_suelto() {
        let ahora = std::time::Instant::now();
        let mut r = EnJuego::default();
        let (e, aviso) = r.paso(Ajustes::default(), None, ahora);
        assert!(e.is_none() && aviso.is_none());
        assert!(!r.activo() && !r.capturado());
        assert!(r.alternar_suelto() && r.suelto());
        r.tomar_de_nuevo();
        assert!(!r.suelto());
        r.alternar_suelto();
        r.parar();
        assert!(!r.suelto());
        // Con perfil pero sin ventana donde jugar: el mouse queda libre (y no se encierra).
        let a = Ajustes {
            perfil: Perfil::APie,
            ..Ajustes::default()
        };
        let (e, aviso) = r.paso(a, None, ahora);
        assert!(e.is_none() && aviso.is_none() && r.activo() && !r.capturado());
        r.parar();
    }

    #[test]
    fn perfiles_y_ajustes() {
        for p in Perfil::TODOS {
            assert_eq!(Perfil::de_clave(p.clave()), p);
        }
        assert_eq!(Perfil::de_clave("otra cosa"), Perfil::Apagado);
        assert_eq!(Perfil::Apagado.otro(true), Perfil::APie);
        assert_eq!(Perfil::Apagado.otro(false), Perfil::Conducir);
        assert_eq!(Perfil::Conducir.otro(true), Perfil::Apagado);
        let a = Ajustes::nuevos(Perfil::APie, 99.0, -1.0, false);
        assert_eq!((a.sensibilidad, a.suavizado), (4.0, 0.0));
        let a = Ajustes::nuevos(Perfil::APie, f64::NAN, f64::INFINITY, false);
        assert_eq!((a.sensibilidad, a.suavizado), (1.0, 0.3));
        // Cambiar de perfil deja el stick al centro.
        let mut r = a_pie();
        r.paso(6, 0, 0, PASO);
        r.cambiar(Ajustes {
            perfil: Perfil::Conducir,
            suavizado: 0.0,
            ..Ajustes::default()
        });
        assert_eq!(r.paso(0, 0, 0, PASO).left_x, 0);
    }
}
