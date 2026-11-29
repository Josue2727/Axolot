// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: módulo nuevo de Axolot.
//! Lo que el visor dice según la consola que llega por la capturadora (Agregar → Capturadora →
//! «Tu consola», o la PS3 por componentes; ver `chiaki_settings::captura`): su nombre en los
//! avisos, el consejo de HDCP o del cable, la carpeta de las capturas y si hay control de la PC
//! por Remote Play. Si no se sabe cuál es (lo guardado antes de poder elegirla), textos
//! neutros.

use chiaki_i18n::t;
pub use chiaki_settings::captura::Fuente;
use chiaki_settings::captura::fuente_de;

/// Lo que el visor sabe de la consola: lo guardado para cada capturadora y la que se abrió.
#[derive(Clone, Debug, Default)]
pub struct Consola {
    guardado: String,
    dispositivo: String,
    pub fuente: Fuente,
}

impl Consola {
    /// La de `dispositivo` (lo de `--dispositivo`) o, si no se pasó, la de la capturadora
    /// elegida en Agregar consola. Al abrir una, [`Consola::abierta`] lo confirma.
    pub fn de_ajustes(s: Option<&chiaki_settings::Settings>, dispositivo: Option<&str>) -> Consola {
        let guardado = s.map(|s| s.plus_captura_consolas()).unwrap_or_default();
        let dispositivo = dispositivo
            .map(str::to_owned)
            .filter(|d| !d.trim().is_empty())
            .or_else(|| s.map(|s| s.plus_captura_dispositivo()))
            .unwrap_or_default();
        Consola::con(guardado, dispositivo)
    }

    /// Con lo guardado en `plus/captura_consolas` y el nombre de la capturadora.
    pub fn con(guardado: String, dispositivo: String) -> Consola {
        let fuente = fuente_de(&guardado, &dispositivo);
        Consola {
            guardado,
            dispositivo,
            fuente,
        }
    }

    /// La capturadora que se abrió de verdad (puede no ser la elegida, si esa no está). `true`
    /// si con eso cambió la consola.
    pub fn abierta(&mut self, dispositivo: &str) -> bool {
        if self.dispositivo == dispositivo {
            return false;
        }
        self.dispositivo = dispositivo.to_owned();
        let antes = self.fuente;
        self.fuente = fuente_de(&self.guardado, dispositivo);
        if self.fuente != antes {
            tracing::info!(
                "capture: console behind this capture card: {:?}",
                self.fuente
            );
        }
        self.fuente != antes
    }
}

/// El nombre en los avisos: «PS5», o «consola» si no se sabe (las frases ya llevan el
/// artículo).
pub fn nombre(f: Fuente) -> &'static str {
    f.nombre().unwrap_or(t!("capture.consola.generica"))
}

/// «Sin señal de la PS5» y cómo encenderla y qué cable revisar.
pub fn sin_senal(f: Fuente) -> String {
    let consejo = match f {
        Fuente::Ps5 | Fuente::Ps4 => t!("capture.senal.encender_ps"),
        Fuente::Ps3 => t!("capture.senal.encender_ps3"),
        Fuente::Xbox => t!("capture.senal.encender_xbox"),
        Fuente::Switch => t!("capture.senal.encender_switch"),
        Fuente::Otra | Fuente::Desconocida => t!("capture.senal.encender_otra"),
    };
    format!(
        "{}\n{consejo}",
        t!("capture.senal.sin_senal", consola = nombre(f))
    )
}

/// La imagen sigue negra: en la PS5 y la PS4, cómo quitar el HDCP en sus ajustes; la PS3 no
/// deja (va por componentes o AV); en las demás, sin consejos de PlayStation.
pub fn hdcp(f: Fuente) -> &'static str {
    match f {
        Fuente::Ps5 => t!("capture.senal.hdcp_ps5"),
        Fuente::Ps4 => t!("capture.senal.hdcp_ps4"),
        Fuente::Ps3 => t!("capture.senal.hdcp_ps3"),
        Fuente::Xbox | Fuente::Switch | Fuente::Otra => t!("capture.senal.hdcp_otra"),
        Fuente::Desconocida => t!("capture.senal.hdcp"),
    }
}

/// «No hay imagen de la PS5 que capturar».
pub fn sin_imagen(f: Fuente) -> String {
    t!("capture.aviso.sin_imagen", consola = nombre(f))
}

/// La grabación se pausó porque no llega imagen.
pub fn grabacion_pausa(f: Fuente) -> String {
    t!("capture.aviso.grabacion_pausa", consola = nombre(f))
}

/// La captura quedó en `Imágenes\<consola>` y en el portapapeles.
pub fn captura_copiada(f: Fuente) -> String {
    t!("capture.aviso.captura_copiada", carpeta = f.etiqueta_archivos())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TODAS: [Fuente; 7] = [
        Fuente::Desconocida,
        Fuente::Ps5,
        Fuente::Ps4,
        Fuente::Ps3,
        Fuente::Xbox,
        Fuente::Switch,
        Fuente::Otra,
    ];

    /// Solo la PS5 y la PS4 reciben el consejo de HDCP de PlayStation; la PS3, el del cable;
    /// ninguna otra nombra a la PS5.
    #[test]
    fn cada_consola_con_su_consejo() {
        assert_eq!(hdcp(Fuente::Ps5), t!("capture.senal.hdcp_ps5"));
        assert_eq!(hdcp(Fuente::Ps4), t!("capture.senal.hdcp_ps4"));
        assert_eq!(hdcp(Fuente::Ps3), t!("capture.senal.hdcp_ps3"));
        for f in [Fuente::Xbox, Fuente::Switch, Fuente::Otra] {
            assert_eq!(hdcp(f), t!("capture.senal.hdcp_otra"), "{f:?}");
        }
        for f in TODAS.into_iter().filter(|f| *f != Fuente::Ps5) {
            for texto in [sin_senal(f), sin_imagen(f), grabacion_pausa(f)] {
                assert!(!texto.contains("PS5"), "{f:?}: {texto}");
            }
        }
        assert!(sin_senal(Fuente::Xbox).contains("Xbox"));
        assert!(sin_imagen(Fuente::Ps3).contains("PS3"));
        assert!(sin_senal(Fuente::Desconocida).contains(t!("capture.consola.generica")));
        assert!(captura_copiada(Fuente::Switch).contains("Switch"));
    }

    /// Se sabe con lo que se pidió al abrir y se corrige con la que se abrió de verdad.
    #[test]
    fn la_consola_de_la_capturadora_abierta() {
        let guardado = chiaki_settings::lista_ini::escribir([
            ["USB3.0 Capture", "ps3"],
            ["Cam Link 4K", "xbox"],
        ]);
        let mut c = Consola::con(guardado.clone(), "USB3.0 Capture".to_owned());
        assert_eq!(c.fuente, Fuente::Ps3);
        assert!(!c.abierta("USB3.0 Capture"));
        assert!(c.abierta("Cam Link 4K"));
        assert_eq!(c.fuente, Fuente::Xbox);
        // Otra capturadora que no está en la lista: no se sabe.
        assert!(c.abierta("Otra"));
        assert_eq!(c.fuente, Fuente::Desconocida);
        // Sin nada guardado, como antes.
        assert_eq!(Consola::con(String::new(), "X".into()).fuente, Fuente::Desconocida);
    }
}
