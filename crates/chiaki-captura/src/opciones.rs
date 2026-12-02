// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Extra: opciones del visor que se eligen en Axolot (Ajustes → Extras → Visor de
//! capturadora): ventana siempre encima, escalado entero, brillo/contraste/gamma y el formato
//! de las capturas F12.
//!
//! El visor corre en su propio proceso, así que mira cada segundo si cambió el archivo de
//! ajustes y, si cambió, los relee: no hace falta cerrarlo para ver el cambio.

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
};

use crate::pantalla::Ajuste;

/// Cada cuánto se mira si cambió el archivo de ajustes.
const CADA: Duration = Duration::from_secs(1);

/// Formato de las capturas F12.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Formato {
    Png,
    Jpg,
}

impl Formato {
    pub fn de(texto: &str) -> Formato {
        match texto.trim().to_ascii_lowercase().as_str() {
            "jpg" | "jpeg" => Formato::Jpg,
            _ => Formato::Png,
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Formato::Png => "png",
            Formato::Jpg => "jpg",
        }
    }
}

/// Extra: la ruta de la LUT de Ajustes. En el log solo sale el nombre del archivo (la ruta
/// completa lleva el nombre de la cuenta de Windows).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct RutaLut(pub String);

impl std::fmt::Debug for RutaLut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let nombre = std::path::Path::new(&self.0)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        write!(f, "{nombre:?}")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Opciones {
    pub encima: bool,
    pub entero: bool,
    /// Esperar el refresco del monitor al presentar (sin cortes en la imagen).
    pub vsync: bool,
    pub ajuste: Ajuste,
    /// Extra: LUT 3D (.cube) de Ajustes; vacía = sin.
    pub lut: RutaLut,
    pub formato: Formato,
    /// Vibración de los mandos que no son DualSense y su fuerza en %.
    pub vibracion: bool,
    pub fuerza: u8,
    /// Avisar cuando un mando queda con poca batería.
    pub bateria: bool,
    /// Extra: control local por HTTP (`None` = apagado); su `Debug` no muestra el token.
    pub control: Option<chiaki_plus::control::Config>,
    /// Extra: el mouse como stick (con «Teclado con la capturadora»).
    pub raton: chiaki_input::raton::Ajustes,
    /// Extra: HDR de la capturadora.
    pub hdr: crate::hdr::Pedido,
    /// Fluidez con IA (AMD FSR Frame Generation 4) en vez de AMF FRC.
    pub fsr_fg: bool,
    /// Extra: quién amplía con F7 (sin NVIDIA).
    pub escalado: crate::escalado::Motor,
    /// Extra: multiplicador, candado del HUD y cadencia de la fluidez.
    pub fluidez: crate::compas::AjustesFluidez,
    /// Extra: retro filter, game lines, picture shape and deinterlacing.
    pub retro: crate::retro::Retro,
    /// Extra: the user's shader preset (.slangp) for the "slang" filter; its `Debug` shows only
    /// the file name, like the LUT's.
    pub slang: RutaLut,
}

impl Default for Opciones {
    fn default() -> Opciones {
        Opciones {
            encima: false,
            entero: false,
            vsync: true,
            ajuste: Ajuste::default(),
            lut: RutaLut::default(),
            formato: Formato::Png,
            vibracion: true,
            fuerza: 100,
            bateria: true,
            control: None,
            raton: chiaki_input::raton::Ajustes::default(),
            hdr: crate::hdr::Pedido::Auto,
            fsr_fg: false,
            escalado: crate::escalado::Motor::Auto,
            fluidez: crate::compas::AjustesFluidez::default(),
            retro: crate::retro::Retro::default(),
            slang: RutaLut::default(),
        }
    }
}

impl Opciones {
    pub fn de(s: &chiaki_settings::Settings) -> Opciones {
        Opciones {
            encima: s.plus_visor_encima(),
            entero: s.plus_visor_entero(),
            vsync: s.plus_visor_vsync(),
            ajuste: Ajuste::nuevo(
                s.plus_brillo() as f32,
                s.plus_contraste() as f32,
                s.plus_gamma() as f32,
            )
            .con_color(
                s.plus_saturacion() as f32,
                s.plus_temperatura() as f32,
                s.plus_lut_fuerza() as f32,
                s.plus_fxaa(),
            ),
            lut: RutaLut(s.plus_lut()),
            formato: Formato::de(&s.plus_captura_formato()),
            vibracion: s.plus_vibracion_otros(),
            fuerza: s.plus_vibracion_fuerza().clamp(0, 200) as u8,
            bateria: s.plus_bateria(),
            control: chiaki_plus::control::Config::de(
                s.plus_control(),
                s.plus_control_puerto(),
                &s.plus_control_token(),
            ),
            raton: chiaki_input::raton::Ajustes::nuevos(
                chiaki_input::raton::Perfil::de_clave(&s.plus_raton_perfil()),
                s.plus_raton_sensibilidad(),
                s.plus_raton_suavizado(),
                s.plus_raton_invertir_y(),
            ),
            hdr: crate::hdr::Pedido::de_clave(&s.plus_captura_hdr()),
            fsr_fg: s.plus_visor_fsr_fg(),
            escalado: crate::escalado::Motor::de_clave(&s.plus_visor_escalado()),
            fluidez: crate::compas::AjustesFluidez {
                multiplicador: crate::compas::multiplicador_de_clave(
                    &s.plus_visor_fluidez_multiplicador(),
                ),
                hud: s.plus_visor_fluidez_hud(),
                cadencia: crate::compas::Cadencia::de_clave(&s.plus_visor_fluidez_cadencia()),
            },
            retro: crate::retro::Retro::de(s),
            slang: RutaLut(s.plus_visor_retro_slang()),
        }
    }

    fn leer() -> Opciones {
        chiaki_settings::Settings::open(None)
            .map(|s| Opciones::de(&s))
            .unwrap_or_default()
    }
}

/// Vigila el archivo de ajustes.
pub struct Vigia {
    ruta: Option<PathBuf>,
    fecha: Option<SystemTime>,
    ultima_vez: Instant,
}

impl Vigia {
    /// Empieza a vigilar y devuelve las opciones de ahora.
    pub fn nuevo() -> (Vigia, Opciones) {
        let ruta = chiaki_settings::Settings::open(None)
            .ok()
            .map(|s| s.paths().settings.clone());
        let mut v = Vigia {
            fecha: None,
            ruta,
            ultima_vez: Instant::now(),
        };
        v.fecha = v.fecha_actual();
        (v, Opciones::leer())
    }

    fn fecha_actual(&self) -> Option<SystemTime> {
        let ruta = self.ruta.as_ref()?;
        std::fs::metadata(ruta).ok()?.modified().ok()
    }

    /// Las opciones nuevas si el archivo cambió desde la última vez (mira como mucho una vez
    /// por segundo).
    pub fn revisar(&mut self, ahora: Instant) -> Option<Opciones> {
        if ahora.duration_since(self.ultima_vez) < CADA {
            return None;
        }
        self.ultima_vez = ahora;
        let fecha = self.fecha_actual();
        if fecha == self.fecha {
            return None;
        }
        self.fecha = fecha;
        Some(Opciones::leer())
    }
}

/// Pone o quita la ventana del visor por encima de las demás.
pub fn poner_encima(hwnd: HWND, encima: bool) {
    let orden = if encima { HWND_TOPMOST } else { HWND_NOTOPMOST };
    // SAFETY: ventana propia; solo cambia el orden, sin mover ni redimensionar.
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(orden),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formato_de_la_captura() {
        assert_eq!(Formato::de(""), Formato::Png);
        assert_eq!(Formato::de("png"), Formato::Png);
        assert_eq!(Formato::de(" JPG "), Formato::Jpg);
        assert_eq!(Formato::de("jpeg"), Formato::Jpg);
        assert_eq!(Formato::de("raro"), Formato::Png);
        assert_eq!(Formato::Jpg.extension(), "jpg");
    }

    #[test]
    fn brillo_y_contraste_en_la_matriz() {
        let m = [
            [1.0, 0.0, 1.5, -0.2],
            [1.0, -0.2, -0.5, 0.1],
            [1.0, 1.8, 0.0, -0.3],
        ];
        // Sin cambios: la misma matriz.
        assert_eq!(Ajuste::default().en_matriz(m), m);
        // Brillo +0,1: solo sube el desplazamiento.
        let b = Ajuste::nuevo(0.1, 1.0, 1.0).en_matriz(m);
        assert!((b[0][3] - (-0.1)).abs() < 1e-6);
        assert_eq!(b[0][..3], m[0][..3]);
        // Contraste 1,5: el gris medio (0,5) se queda donde está.
        let c = Ajuste::nuevo(0.0, 1.5, 1.0).en_matriz([[1.0, 0.0, 0.0, 0.0]; 3]);
        assert!((0.5 * c[0][0] + c[0][3] - 0.5).abs() < 1e-6);
        // Valores raros se acotan.
        assert_eq!(
            Ajuste::nuevo(9.0, f32::NAN, 0.0),
            Ajuste {
                brillo: 0.5,
                contraste: 1.0,
                gamma: 0.5,
                ..Ajuste::default()
            }
        );
        // Extra: el color también se acota.
        let a = Ajuste::default().con_color(5.0, -9.0, f32::NAN, true);
        assert_eq!((a.saturacion, a.temperatura, a.lut_fuerza, a.fxaa), (2.0, -1.0, 1.0, true));
        assert_eq!(format!("{:?}", RutaLut("C:/carpeta/Película.cube".into())), "\"Película.cube\"");
    }
}
