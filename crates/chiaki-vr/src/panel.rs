//! La cuenta del panel: dónde va y qué tamaño tiene la pantalla virtual (en metros, en el
//! sistema de OpenXR: +Y arriba, −Z adelante, mano derecha).

/// Límites de lo que se puede elegir en Ajustes.
pub const ANCHO_MIN: f32 = 1.0;
pub const ANCHO_MAX: f32 = 10.0;
pub const DISTANCIA_MIN: f32 = 1.0;
pub const DISTANCIA_MAX: f32 = 10.0;
/// De fábrica: 3 m de ancho a 2,5 m, como una pantalla de cine en casa (~60° de ancho).
pub const ANCHO_POR_DEFECTO: f32 = 3.0;
pub const DISTANCIA_POR_DEFECTO: f32 = 2.5;

/// La pantalla virtual.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Panel {
    /// Ancho en metros.
    pub ancho: f32,
    /// Distancia a los ojos en metros.
    pub distancia: f32,
}

impl Default for Panel {
    fn default() -> Self {
        Panel { ancho: ANCHO_POR_DEFECTO, distancia: DISTANCIA_POR_DEFECTO }
    }
}

/// Posición y orientación (cuaternión x, y, z, w) en el espacio de referencia.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub posicion: [f32; 3],
    pub orientacion: [f32; 4],
}

impl Panel {
    /// Con los valores acotados (lo que no es un número vuelve al de fábrica).
    pub fn nuevo(ancho: f32, distancia: f32) -> Self {
        let acotar = |v: f32, min: f32, max: f32, defecto: f32| {
            if v.is_finite() { v.clamp(min, max) } else { defecto }
        };
        Panel {
            ancho: acotar(ancho, ANCHO_MIN, ANCHO_MAX, ANCHO_POR_DEFECTO),
            distancia: acotar(distancia, DISTANCIA_MIN, DISTANCIA_MAX, DISTANCIA_POR_DEFECTO),
        }
    }

    /// Ancho y alto en metros para un video de `w`×`h` (se respeta su forma).
    pub fn tamano(&self, w: u32, h: u32) -> (f32, f32) {
        let aspecto = if w == 0 || h == 0 { 16.0 / 9.0 } else { w as f32 / h as f32 };
        (self.ancho, self.ancho / aspecto)
    }

    /// Cuánto ocupa a lo ancho, en grados.
    pub fn angulo_horizontal(&self) -> f32 {
        (2.0 * (self.ancho / 2.0 / self.distancia).atan()).to_degrees()
    }

    /// La diagonal en pulgadas para un video de `w`×`h` (para decirlo como una tele).
    pub fn pulgadas(&self, w: u32, h: u32) -> f32 {
        let (a, b) = self.tamano(w, h);
        a.hypot(b) / 0.0254
    }

    /// Dónde va el panel: delante de `cabeza` (posición) mirando hacia `yaw` (radianes, giro
    /// sobre +Y; 0 = hacia −Z), de frente a quien mira. El centro, a la altura de los ojos.
    pub fn pose(&self, cabeza: [f32; 3], yaw: f32) -> Pose {
        let (s, c) = yaw.sin_cos();
        let adelante = [-s, 0.0, -c];
        let (sm, cm) = (yaw / 2.0).sin_cos();
        Pose {
            posicion: [
                cabeza[0] + adelante[0] * self.distancia,
                cabeza[1],
                cabeza[2] + adelante[2] * self.distancia,
            ],
            orientacion: [0.0, sm, 0.0, cm],
        }
    }
}

/// El giro sobre +Y (yaw) de una orientación (x, y, z, w), para poner el panel hacia donde se
/// mira sin inclinarlo.
pub fn yaw_de(q: [f32; 4]) -> f32 {
    let [x, y, z, w] = q;
    // Hacia dónde apunta −Z rotado por q, proyectado en el piso.
    let fx = -2.0 * (x * z + w * y);
    let fz = -(1.0 - 2.0 * (x * x + y * y));
    (-fx).atan2(-fz)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cerca(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn tamano_y_angulo() {
        let p = Panel::default();
        let (w, h) = p.tamano(1920, 1080);
        assert!(cerca(w, 3.0) && cerca(h, 3.0 * 9.0 / 16.0));
        assert!(cerca(p.angulo_horizontal(), 61.927));
        // 3 m de ancho en 16:9 son unas 135 pulgadas.
        assert!((p.pulgadas(1920, 1080) - 135.5).abs() < 0.5);
        assert_eq!(p.tamano(0, 0), p.tamano(16, 9));
        assert_eq!(Panel::nuevo(50.0, 0.1), Panel { ancho: ANCHO_MAX, distancia: DISTANCIA_MIN });
        assert_eq!(Panel::nuevo(f32::NAN, f32::INFINITY), Panel::default());
    }

    #[test]
    fn el_panel_va_delante_y_de_frente() {
        let p = Panel::nuevo(3.0, 2.0);
        let recto = p.pose([0.0, 1.6, 0.0], 0.0);
        assert_eq!(recto.posicion, [0.0, 1.6, -2.0]);
        assert_eq!(recto.orientacion, [0.0, 0.0, 0.0, 1.0]);
        // Girando 90° a la izquierda (sobre +Y), el panel queda a la izquierda (−X).
        let izq = p.pose([1.0, 1.6, 1.0], std::f32::consts::FRAC_PI_2);
        assert!(cerca(izq.posicion[0], -1.0) && cerca(izq.posicion[2], 1.0));
        let o = izq.orientacion;
        assert!(cerca(o[1], std::f32::consts::FRAC_1_SQRT_2) && cerca(o[3], std::f32::consts::FRAC_1_SQRT_2));
    }

    #[test]
    fn el_yaw_sale_de_la_orientacion() {
        for grados in [-170.0f32, -90.0, -30.0, 0.0, 45.0, 120.0] {
            let y = grados.to_radians();
            let q = [0.0, (y / 2.0).sin(), 0.0, (y / 2.0).cos()];
            assert!(cerca(yaw_de(q), y), "{grados}: {}", yaw_de(q).to_degrees());
        }
        // Mirando para abajo 30° no cambia el yaw.
        let pitch = (-30.0f32).to_radians();
        let q = [(pitch / 2.0).sin(), 0.0, 0.0, (pitch / 2.0).cos()];
        assert!(cerca(yaw_de(q), 0.0));
    }
}
