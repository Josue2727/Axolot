//! Extra: el mouse como stick en Remote Play (ver `chiaki_input::raton`).
//!
//! Con un perfil elegido (Ajustes › Control › Mouse como mando, o el menú rápido), el mouse queda
//! «dentro» del juego mientras la ventana está al frente y el menú cerrado: el puntero se esconde
//! y se encierra en el centro de la ventana, y lo que se mueve va al stick. Ctrl+Alt+M lo suelta
//! (y lo vuelve a tomar); un clic en la imagen también lo vuelve a tomar. Por ahora solo en
//! Windows (Raw Input); en Linux la fila no aparece.

use chiaki_i18n::t;
use chiaki_input::raton::{Ajustes, Perfil};

pub use chiaki_input::raton::{EnJuego as RatonStream, DISPONIBLE};

/// El nombre del perfil (menú rápido y Ajustes).
pub fn nombre(p: Perfil) -> &'static str {
    match p {
        Perfil::Apagado => t!("raton.apagado"),
        Perfil::APie => t!("raton.pie"),
        Perfil::Conducir => t!("raton.conducir"),
    }
}

/// La hoja de referencia del perfil: qué hace cada cosa del mouse y cómo soltarlo.
pub fn ayuda(p: Perfil) -> &'static str {
    match p {
        Perfil::Apagado => t!("raton.perfil_desc"),
        Perfil::APie => t!("raton.ayuda_pie"),
        Perfil::Conducir => t!("raton.ayuda_conducir"),
    }
}

/// Los ajustes del mouse guardados.
pub fn ajustes_de(s: &chiaki_settings::settings::Settings) -> Ajustes {
    Ajustes::nuevos(
        if DISPONIBLE {
            Perfil::de_clave(&s.plus_raton_perfil())
        } else {
            Perfil::Apagado
        },
        s.plus_raton_sensibilidad(),
        s.plus_raton_suavizado(),
        s.plus_raton_invertir_y(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nombres_y_ayudas() {
        for p in Perfil::TODOS {
            assert!(!nombre(p).starts_with("raton."), "{p:?}");
            assert!(!ayuda(p).starts_with("raton."), "{p:?}");
        }
        assert!(ayuda(Perfil::APie).contains("Ctrl+Alt+M"));
        assert!(ayuda(Perfil::Conducir).contains("Ctrl+Alt+M"));
    }
}
