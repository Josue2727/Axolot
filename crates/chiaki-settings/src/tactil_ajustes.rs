// SPDX-License-Identifier: AGPL-3.0-only
//! Extra: pantallas táctiles (ver docs/TACTIL.md). Todo viene apagado o en «automático», que no
//! cambia nada para quien usa mouse y teclado:
//!
//! - `settings/modo_tactil`: la interfaz para el dedo (botones y deslizadores más grandes,
//!   teclado en pantalla). 0 automático (al tocar la pantalla, hasta que se use el mouse),
//!   1 siempre, 2 nunca.
//! - `settings/pantalla_en_juego`: la pantalla táctil durante el juego. 0 panel táctil directo
//!   (la imagen entera es el panel del DualSense), 1 tipo trackpad (el dedo mueve el toque),
//!   2 nada.
//! - `settings/mando_en_pantalla`: el mando en pantalla. 0 automático (al tocar la pantalla sin
//!   un mando conectado), 1 siempre, 2 nunca.
//! - `settings/mando_en_pantalla_opacidad`: opacidad de sus botones, 10–100 %.
//! - `mando_en_pantalla/perfiles`: los perfiles (nombre y disposición, con `lista_ini`); qué
//!   significa la disposición lo sabe chiaki-ui. `mando_en_pantalla/perfil`: el que se usa.

use crate::ini::Value;
use crate::lista_ini;

use super::Settings;

const MODO_TACTIL: &str = "settings/modo_tactil";
const PANTALLA_EN_JUEGO: &str = "settings/pantalla_en_juego";
const MANDO_EN_PANTALLA: &str = "settings/mando_en_pantalla";
const OPACIDAD: &str = "settings/mando_en_pantalla_opacidad";
const PERFILES: &str = "mando_en_pantalla/perfiles";
const PERFIL: &str = "mando_en_pantalla/perfil";

/// Opacidad de los botones del mando en pantalla si no se cambió (%).
pub const OPACIDAD_POR_DEFECTO: u8 = 45;

/// Cuándo la interfaz se agranda para el dedo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ModoTactil {
    /// Al tocar la pantalla, hasta que se vuelva a usar el mouse.
    #[default]
    Automatico,
    Siempre,
    Nunca,
}

/// Qué hace la pantalla táctil durante el juego.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PantallaEnJuego {
    /// La imagen entera es el panel táctil del DualSense (como chiaki-ng en la Steam Deck).
    #[default]
    PanelDirecto,
    /// Como el trackpad de una laptop: el dedo mueve el toque desde donde quedó.
    PanelTrackpad,
    /// Nada (los toques solo manejan la interfaz).
    Nada,
}

/// Cuándo se ve el mando en pantalla.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MandoEnPantalla {
    /// Al tocar la pantalla si no hay un mando conectado.
    #[default]
    Automatico,
    Siempre,
    Nunca,
}

macro_rules! enum_u64 {
    ($t:ident { $($v:ident = $n:expr),+ $(,)? }) => {
        impl $t {
            /// El valor guardado en el INI (lo desconocido vuelve al de por defecto).
            pub fn desde(v: u64) -> Self {
                match v {
                    $($n => Self::$v,)+
                    _ => Self::default(),
                }
            }

            pub fn valor(self) -> u64 {
                match self {
                    $(Self::$v => $n,)+
                }
            }
        }
    };
}

enum_u64!(ModoTactil { Automatico = 0, Siempre = 1, Nunca = 2 });
enum_u64!(PantallaEnJuego { PanelDirecto = 0, PanelTrackpad = 1, Nada = 2 });
enum_u64!(MandoEnPantalla { Automatico = 0, Siempre = 1, Nunca = 2 });

impl Settings {
    pub fn modo_tactil(&self) -> ModoTactil {
        ModoTactil::desde(self.store.uint_or(MODO_TACTIL, 0))
    }

    pub fn set_modo_tactil(&mut self, modo: ModoTactil) {
        self.store.set_value(MODO_TACTIL, Value::UInt(modo.valor()));
    }

    pub fn pantalla_en_juego(&self) -> PantallaEnJuego {
        PantallaEnJuego::desde(self.store.uint_or(PANTALLA_EN_JUEGO, 0))
    }

    pub fn set_pantalla_en_juego(&mut self, modo: PantallaEnJuego) {
        self.store.set_value(PANTALLA_EN_JUEGO, Value::UInt(modo.valor()));
    }

    pub fn mando_en_pantalla(&self) -> MandoEnPantalla {
        MandoEnPantalla::desde(self.store.uint_or(MANDO_EN_PANTALLA, 0))
    }

    pub fn set_mando_en_pantalla(&mut self, modo: MandoEnPantalla) {
        self.store.set_value(MANDO_EN_PANTALLA, Value::UInt(modo.valor()));
    }

    /// Opacidad de los botones del mando en pantalla, 10–100 (%).
    pub fn mando_en_pantalla_opacidad(&self) -> u8 {
        self.store
            .uint_or(OPACIDAD, u64::from(OPACIDAD_POR_DEFECTO))
            .clamp(10, 100) as u8
    }

    pub fn set_mando_en_pantalla_opacidad(&mut self, opacidad: u8) {
        self.store.set_value(OPACIDAD, Value::UInt(u64::from(opacidad.clamp(10, 100))));
    }

    /// Los perfiles del mando en pantalla: (nombre, disposición), en orden.
    pub fn perfiles_mando_pantalla(&self) -> Vec<(String, String)> {
        lista_ini::leer(&self.store.string_or(PERFILES, ""))
            .into_iter()
            .filter_map(|campos| match campos.as_slice() {
                [nombre, disposicion] if !nombre.trim().is_empty() => {
                    Some((nombre.clone(), disposicion.clone()))
                }
                _ => None,
            })
            .collect()
    }

    pub fn set_perfiles_mando_pantalla(&mut self, perfiles: &[(String, String)]) {
        let texto = lista_ini::escribir(
            perfiles
                .iter()
                .filter(|(nombre, _)| !nombre.trim().is_empty())
                .map(|(nombre, disposicion)| [nombre.as_str(), disposicion.as_str()]),
        );
        self.store.set_value(PERFILES, Value::Str(texto));
    }

    /// El perfil del mando en pantalla que se usa (vacío: la disposición de fábrica).
    pub fn perfil_mando_pantalla(&self) -> String {
        self.store.string_or(PERFIL, "")
    }

    pub fn set_perfil_mando_pantalla(&mut self, nombre: String) {
        self.store.set_value(PERFIL, Value::Str(nombre));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::settings::SettingsPaths;

    /// Ajustes en una carpeta temporal propia (se borra al terminar).
    struct Carpeta(std::path::PathBuf);

    impl Drop for Carpeta {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn ajustes(nombre: &str) -> (Settings, Carpeta) {
        let base = std::env::temp_dir().join(format!(
            "axolot-tactil-{nombre}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&base).unwrap();
        let paths = SettingsPaths {
            settings: base.join("settings.ini"),
            default_settings: base.join("settings.ini"),
            placebo: base.join("placebo_render_params.ini"),
            base: base.clone(),
        };
        (Settings::open_at(paths).unwrap(), Carpeta(base))
    }

    #[test]
    fn por_defecto_nada_cambia_para_el_mouse() {
        let (s, _dir) = ajustes("defecto");
        assert_eq!(s.modo_tactil(), ModoTactil::Automatico);
        assert_eq!(s.pantalla_en_juego(), PantallaEnJuego::PanelDirecto);
        assert_eq!(s.mando_en_pantalla(), MandoEnPantalla::Automatico);
        assert_eq!(s.mando_en_pantalla_opacidad(), OPACIDAD_POR_DEFECTO);
        assert!(s.perfiles_mando_pantalla().is_empty());
        assert_eq!(s.perfil_mando_pantalla(), "");
    }

    #[test]
    fn se_guardan_y_se_leen() {
        let (mut s, _dir) = ajustes("guardar");
        s.set_modo_tactil(ModoTactil::Siempre);
        s.set_pantalla_en_juego(PantallaEnJuego::PanelTrackpad);
        s.set_mando_en_pantalla(MandoEnPantalla::Nunca);
        s.set_mando_en_pantalla_opacidad(250);
        assert_eq!(s.modo_tactil(), ModoTactil::Siempre);
        assert_eq!(s.pantalla_en_juego(), PantallaEnJuego::PanelTrackpad);
        assert_eq!(s.mando_en_pantalla(), MandoEnPantalla::Nunca);
        assert_eq!(s.mando_en_pantalla_opacidad(), 100);
        assert_eq!(ModoTactil::desde(99), ModoTactil::Automatico);

        let perfiles = vec![
            ("Tablet; «grande», 100%".to_owned(), "cruz:0.9:0.7:1.2".to_owned()),
            ("  ".to_owned(), "se descarta".to_owned()),
            ("Celular".to_owned(), String::new()),
        ];
        s.set_perfiles_mando_pantalla(&perfiles);
        s.set_perfil_mando_pantalla("Celular".to_owned());
        assert_eq!(
            s.perfiles_mando_pantalla(),
            vec![perfiles[0].clone(), perfiles[2].clone()]
        );
        assert_eq!(s.perfil_mando_pantalla(), "Celular");
    }
}
