// SPDX-License-Identifier: AGPL-3.0-only
//! Extra: «Pantalla grande en VR» (ver docs/VR.md). Viene apagado.
//!
//! - `settings/vr_pantalla_grande`: al empezar el juego, el video también se ve en el visor
//!   (OpenXR), en una pantalla virtual.
//! - `settings/vr_ancho`: el ancho de esa pantalla, en metros (1–10; de fábrica 3).
//! - `settings/vr_distancia`: a qué distancia está, en metros (1–10; de fábrica 2,5).

use crate::ini::Value;

use super::Settings;

const PANTALLA_GRANDE: &str = "settings/vr_pantalla_grande";
const ANCHO: &str = "settings/vr_ancho";
const DISTANCIA: &str = "settings/vr_distancia";

/// Lo que se puede elegir, en metros (lo mismo que acepta chiaki-vr).
pub const VR_METROS: (f64, f64) = (1.0, 10.0);
pub const VR_ANCHO_POR_DEFECTO: f64 = 3.0;
pub const VR_DISTANCIA_POR_DEFECTO: f64 = 2.5;

fn metros(v: f64, defecto: f64) -> f64 {
    if v.is_finite() { v.clamp(VR_METROS.0, VR_METROS.1) } else { defecto }
}

impl Settings {
    pub fn vr_pantalla_grande(&self) -> bool {
        self.store.bool_or(PANTALLA_GRANDE, false)
    }

    pub fn set_vr_pantalla_grande(&mut self, si: bool) {
        self.store.set_value(PANTALLA_GRANDE, Value::Bool(si));
    }

    /// Ancho de la pantalla virtual, en metros.
    pub fn vr_ancho(&self) -> f64 {
        metros(self.store.float_or(ANCHO, VR_ANCHO_POR_DEFECTO), VR_ANCHO_POR_DEFECTO)
    }

    pub fn set_vr_ancho(&mut self, m: f64) {
        self.store.set_value(ANCHO, Value::Float(metros(m, VR_ANCHO_POR_DEFECTO)));
    }

    /// Distancia a la pantalla virtual, en metros.
    pub fn vr_distancia(&self) -> f64 {
        metros(self.store.float_or(DISTANCIA, VR_DISTANCIA_POR_DEFECTO), VR_DISTANCIA_POR_DEFECTO)
    }

    pub fn set_vr_distancia(&mut self, m: f64) {
        self.store.set_value(DISTANCIA, Value::Float(metros(m, VR_DISTANCIA_POR_DEFECTO)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::settings::SettingsPaths;

    struct Carpeta(std::path::PathBuf);

    impl Drop for Carpeta {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn ajustes() -> (Settings, Carpeta) {
        let base = std::env::temp_dir().join(format!(
            "axolot-vr-ajustes-{}-{}",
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
    fn viene_apagado_y_los_metros_se_acotan() {
        let (mut s, _dir) = ajustes();
        assert!(!s.vr_pantalla_grande());
        assert_eq!(s.vr_ancho(), VR_ANCHO_POR_DEFECTO);
        assert_eq!(s.vr_distancia(), VR_DISTANCIA_POR_DEFECTO);
        s.set_vr_pantalla_grande(true);
        s.set_vr_ancho(25.0);
        s.set_vr_distancia(0.2);
        assert!(s.vr_pantalla_grande());
        assert_eq!(s.vr_ancho(), VR_METROS.1);
        assert_eq!(s.vr_distancia(), VR_METROS.0);
        s.set_vr_ancho(f64::NAN);
        assert_eq!(s.vr_ancho(), VR_ANCHO_POR_DEFECTO);
        s.set_vr_ancho(4.5);
        assert_eq!(s.vr_ancho(), 4.5);
    }
}
