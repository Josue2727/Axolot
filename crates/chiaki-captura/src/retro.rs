// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Extra: retro filters for the capture card viewer (Settings > Extras > Capture card viewer):
//! an old TV (scanlines, shadow mask and a curved screen), a flat CRT monitor (PVM), scanlines
//! only or sharp pixels at any size; plus the game's line count, the picture shape (4:3, 8:7,
//! 16:9) and deinterlacing for 480i/576i.
//!
//! The shaders are in `pantalla.rs` (`ps_retro`); this module turns the settings into the
//! numbers they need and works out where the picture goes in the window.

use chiaki_i18n::t;

/// The retro filter (`plus/visor_retro`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filtro {
    #[default]
    Apagado,
    /// An old TV: soft scanlines, shadow mask and a slightly curved screen.
    Crt,
    /// A flat professional CRT monitor (Sony PVM style): sharper scanlines and an aperture
    /// grille.
    Pvm,
    /// Scanlines only: no mask or curve.
    Lineas,
    /// Sharp pixels at any size (sharp-bilinear): crisp like integer scaling, without the black
    /// borders, and without the shimmering of nearest-neighbor scaling.
    Nitido,
    /// The user's RetroArch shader preset (`.slangp`, see [`crate::slang`]; Windows only).
    Slang,
}

impl Filtro {
    pub const TODOS: [Filtro; 6] = [
        Filtro::Apagado,
        Filtro::Crt,
        Filtro::Pvm,
        Filtro::Lineas,
        Filtro::Nitido,
        Filtro::Slang,
    ];

    /// From the settings key; anything else or empty = off.
    pub fn de_clave(s: &str) -> Filtro {
        match s.trim() {
            "crt" => Filtro::Crt,
            "pvm" => Filtro::Pvm,
            "scanlines" => Filtro::Lineas,
            "sharp" => Filtro::Nitido,
            "slang" => Filtro::Slang,
            _ => Filtro::Apagado,
        }
    }

    pub fn clave(self) -> &'static str {
        match self {
            Filtro::Apagado => "off",
            Filtro::Crt => "crt",
            Filtro::Pvm => "pvm",
            Filtro::Lineas => "scanlines",
            Filtro::Nitido => "sharp",
            Filtro::Slang => "slang",
        }
    }

    pub fn nombre(self) -> &'static str {
        match self {
            Filtro::Apagado => t!("retro.apagado"),
            Filtro::Crt => t!("retro.crt"),
            Filtro::Pvm => t!("retro.pvm"),
            Filtro::Lineas => t!("retro.lineas"),
            Filtro::Nitido => t!("retro.nitido"),
            Filtro::Slang => t!("retro.slang"),
        }
    }

    /// The filters that draw scanlines (they use the game's line count).
    pub fn con_lineas(self) -> bool {
        matches!(self, Filtro::Crt | Filtro::Pvm | Filtro::Lineas)
    }

    /// The shader's number (`retro.x`). The user's preset draws through librashader; when it
    /// can't, the retro pass draws without a filter.
    fn numero(self) -> f32 {
        match self {
            Filtro::Apagado | Filtro::Slang => 0.0,
            Filtro::Crt => 1.0,
            Filtro::Pvm => 2.0,
            Filtro::Lineas => 3.0,
            Filtro::Nitido => 4.0,
        }
    }
}

/// The game's lines (`plus/visor_retro_lineas`): the scanlines follow them, not the capture's
/// lines (a 240-line game usually reaches the capture card as 480p, 720p or 1080p).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lineas {
    #[default]
    Auto,
    L224,
    L240,
    L480,
}

impl Lineas {
    pub const TODOS: [Lineas; 4] = [Lineas::Auto, Lineas::L224, Lineas::L240, Lineas::L480];

    pub fn de_clave(s: &str) -> Lineas {
        match s.trim() {
            "224" => Lineas::L224,
            "240" => Lineas::L240,
            "480" => Lineas::L480,
            _ => Lineas::Auto,
        }
    }

    pub fn clave(self) -> &'static str {
        match self {
            Lineas::Auto => "auto",
            Lineas::L224 => "224",
            Lineas::L240 => "240",
            Lineas::L480 => "480",
        }
    }

    /// For the Settings list (console names and numbers aren't translated).
    pub fn nombre(self) -> String {
        match self {
            Lineas::Auto => t!("captura_hdr.auto").to_owned(),
            Lineas::L224 => "224 (SNES, Mega Drive)".to_owned(),
            Lineas::L240 => "240 (NES, PS1, N64, Saturn)".to_owned(),
            Lineas::L480 => "480 (PS2, Dreamcast, GameCube, Wii)".to_owned(),
        }
    }

    /// The game's lines for a capture `alto` lines tall. Automatic: up to 300 lines the capture
    /// is the game; up to 600 (480p, 576p) it's a line-doubled 240p or 288p game; above that
    /// (720p, 1080p from an upscaler) 240.
    pub fn contar(self, alto: u32) -> u32 {
        match self {
            Lineas::L224 => 224,
            Lineas::L240 => 240,
            Lineas::L480 => 480,
            Lineas::Auto if alto <= 300 => alto.max(1),
            Lineas::Auto if alto <= 600 => alto / 2,
            Lineas::Auto => 240,
        }
    }
}

/// The picture shape (`plus/visor_forma`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Forma {
    /// As it arrives, with square pixels.
    #[default]
    Auto,
    Cuatro3,
    /// The SNES and NES picture with square pixels (256 × 224).
    Ocho7,
    Dieciseis9,
}

impl Forma {
    pub const TODOS: [Forma; 4] = [Forma::Auto, Forma::Cuatro3, Forma::Ocho7, Forma::Dieciseis9];

    pub fn de_clave(s: &str) -> Forma {
        match s.trim() {
            "4:3" => Forma::Cuatro3,
            "8:7" => Forma::Ocho7,
            "16:9" => Forma::Dieciseis9,
            _ => Forma::Auto,
        }
    }

    pub fn clave(self) -> &'static str {
        match self {
            Forma::Auto => "auto",
            Forma::Cuatro3 => "4:3",
            Forma::Ocho7 => "8:7",
            Forma::Dieciseis9 => "16:9",
        }
    }

    pub fn nombre(self) -> &'static str {
        match self {
            Forma::Auto => t!("retro.forma_auto"),
            Forma::Cuatro3 => "4:3",
            Forma::Ocho7 => "8:7",
            Forma::Dieciseis9 => "16:9",
        }
    }

    /// Width over height (`None` = the capture's own).
    pub fn proporcion(self) -> Option<f32> {
        match self {
            Forma::Auto => None,
            Forma::Cuatro3 => Some(4.0 / 3.0),
            Forma::Ocho7 => Some(8.0 / 7.0),
            Forma::Dieciseis9 => Some(16.0 / 9.0),
        }
    }
}

/// What the viewer does with retro games.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Retro {
    pub filtro: Filtro,
    pub lineas: Lineas,
    pub forma: Forma,
    /// Blend each line with its neighbors: the two fields of a 480i/576i frame in motion stop
    /// showing as comb lines.
    pub desentrelazar: bool,
}

impl Retro {
    pub fn de(s: &chiaki_settings::Settings) -> Retro {
        Retro {
            filtro: Filtro::de_clave(&s.plus_visor_retro()),
            lineas: Lineas::de_clave(&s.plus_visor_retro_lineas()),
            forma: Forma::de_clave(&s.plus_visor_forma()),
            desentrelazar: s.plus_visor_desentrelazar(),
        }
    }

    /// Whether the viewer needs the retro pass (the shape alone doesn't: it only moves the
    /// picture).
    pub fn activo(&self) -> bool {
        self.filtro != Filtro::Apagado || self.desentrelazar
    }

    /// The shader constants for a `video` capture drawn `caja` big (width, height):
    /// `retro` = (filter, game lines, game columns, deinterlace), `crt` = (curve, mask strength,
    /// scanline hardness, pixel hardness) and `luz` = (brightness boost, 0, 0, 0).
    ///
    /// The hardness values are the exponents of the Gaussian scanline and pixel shapes of
    /// Timothy Lottes' public-domain CRT shader (more negative = sharper). Scanlines and the mask
    /// darken the picture, so it gets a boost (in linear light) to look about as bright.
    pub fn constantes(&self, video: (u32, u32), caja: (f32, f32)) -> [[f32; 4]; 3] {
        let lineas = self.lineas.contar(video.1) as f32;
        let columnas = (lineas * caja.0 / caja.1.max(1.0)).round().max(1.0);
        let (curva, mascara, linea, pixel, luz) = match self.filtro {
            Filtro::Crt => (1.0, 0.5, -8.0, -3.0, 1.4),
            Filtro::Pvm => (0.0, 0.3, -12.0, -4.0, 1.5),
            Filtro::Lineas => (0.0, 0.0, -8.0, -4.0, 1.3),
            Filtro::Apagado | Filtro::Nitido | Filtro::Slang => (0.0, 0.0, 0.0, 0.0, 1.0),
        };
        [
            [
                self.filtro.numero(),
                lineas,
                columnas,
                if self.desentrelazar { 1.0 } else { 0.0 },
            ],
            [curva, mascara, linea, pixel],
            [luz, 0.0, 0.0, 0.0],
        ]
    }
}

/// Where the picture goes in a `destino` window: x, y, width, height. With a shape, the picture
/// fills the window at that shape; with integer scaling as well, its height grows in whole steps
/// (1×, 2×, 3×…) of the capture's height.
pub fn caja(
    fuente: (u32, u32),
    destino: (u32, u32),
    forma: Forma,
    entero: bool,
) -> (f32, f32, f32, f32) {
    let Some(p) = forma.proporcion() else {
        return if entero {
            crate::formato::encajar_entero(fuente, destino)
        } else {
            crate::formato::encajar(fuente, destino)
        };
    };
    let (dw, dh) = (destino.0.max(1) as f32, destino.1.max(1) as f32);
    let fh = fuente.1.max(1) as f32;
    let mut h = dh.min(dw / p);
    if entero {
        let veces = (h / fh).floor();
        if veces >= 1.0 {
            h = veces * fh;
        }
    }
    let (w, h) = ((h * p).round(), h.round());
    (((dw - w) / 2.0).floor(), ((dh - h) / 2.0).floor(), w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn las_claves_van_y_vuelven() {
        for f in Filtro::TODOS {
            assert_eq!(Filtro::de_clave(f.clave()), f);
            assert!(chiaki_settings::presets::FILTROS_RETRO.contains(&f.clave()));
        }
        for l in Lineas::TODOS {
            assert_eq!(Lineas::de_clave(l.clave()), l);
            assert!(chiaki_settings::presets::LINEAS_RETRO.contains(&l.clave()));
        }
        for f in Forma::TODOS {
            assert_eq!(Forma::de_clave(f.clave()), f);
            assert!(chiaki_settings::presets::FORMAS.contains(&f.clave()));
        }
        assert_eq!(Filtro::de_clave(""), Filtro::Apagado);
        assert_eq!(Lineas::de_clave("x"), Lineas::Auto);
        assert_eq!(Forma::de_clave(""), Forma::Auto);
    }

    #[test]
    fn lineas_del_juego() {
        assert_eq!(Lineas::Auto.contar(240), 240);
        assert_eq!(Lineas::Auto.contar(224), 224);
        assert_eq!(Lineas::Auto.contar(480), 240);
        assert_eq!(Lineas::Auto.contar(576), 288);
        assert_eq!(Lineas::Auto.contar(720), 240);
        assert_eq!(Lineas::Auto.contar(1080), 240);
        assert_eq!(Lineas::L480.contar(1080), 480);
        let r = Retro {
            filtro: Filtro::Crt,
            forma: Forma::Cuatro3,
            ..Retro::default()
        };
        // 240 lines on a 4:3 picture: 320 columns.
        let c = r.constantes((1280, 720), (1440.0, 1080.0));
        assert_eq!(c[0], [1.0, 240.0, 320.0, 0.0]);
        assert!(r.activo());
        assert!(!Retro::default().activo());
        let solo_forma = Retro {
            forma: Forma::Ocho7,
            ..Retro::default()
        };
        assert!(
            !solo_forma.activo(),
            "the shape alone only moves the picture"
        );
    }

    #[test]
    fn la_forma_decide_la_caja() {
        // As captured: the same as before.
        assert_eq!(
            caja((1280, 720), (1920, 1080), Forma::Auto, false),
            crate::formato::encajar((1280, 720), (1920, 1080))
        );
        // 4:3 in a 16:9 window: full height, black bars at the sides.
        assert_eq!(
            caja((1280, 720), (1920, 1080), Forma::Cuatro3, false),
            (240.0, 0.0, 1440.0, 1080.0)
        );
        // 8:7 from a 720×480 capture.
        let (_, _, w, h) = caja((720, 480), (1920, 1080), Forma::Ocho7, false);
        assert_eq!((w, h), (1234.0, 1080.0));
        // 16:9 in a 4:3 window: full width.
        assert_eq!(
            caja((720, 480), (1024, 768), Forma::Dieciseis9, false),
            (0.0, 96.0, 1024.0, 576.0)
        );
        // With integer scaling: 480 lines fit twice in 1080 (960), at 4:3.
        assert_eq!(
            caja((720, 480), (1920, 1080), Forma::Cuatro3, true),
            (320.0, 60.0, 1280.0, 960.0)
        );
        // Smaller than one step: it shrinks as usual.
        let (_, _, _, h) = caja((720, 480), (640, 360), Forma::Cuatro3, true);
        assert_eq!(h, 360.0);
    }
}
