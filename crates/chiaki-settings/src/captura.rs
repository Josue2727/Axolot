// SPDX-License-Identifier: AGPL-3.0-only
// Extra: módulo nuevo de Axolot.
//! Qué consola hay detrás de cada capturadora (`plus/captura_consolas`). La app la muestra
//! con su nombre en Inicio y en Consolas, y el visor (otro proceso) da los consejos que le
//! tocan: HDCP, cable, carpeta de las capturas y nombre de los clips.
//!
//! Se guarda como lista corta ([`crate::lista_ini`]): `nombre + id` por capturadora. Sin la
//! clave, o sin esa capturadora en la lista, la consola no se sabe ([`Fuente::Desconocida`]):
//! es lo guardado antes de esto, y el visor la trata con textos neutros.

use crate::lista_ini;

/// Qué llega por la capturadora.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fuente {
    /// No se eligió (lo guardado antes de esto): cualquier consola por HDMI.
    #[default]
    Desconocida,
    Ps5,
    Ps4,
    /// Por cable de componentes o AV (por HDMI no se puede: ver `docs/PS3.md`).
    Ps3,
    /// Xbox One o Series.
    Xbox,
    Switch,
    /// Otra consola (retro, una PC…): sin consejos de PlayStation.
    Otra,
}

impl Fuente {
    /// Las que se eligen para una capturadora HDMI, en el orden del asistente (la PS3 tiene su
    /// propia entrada en «Qué conectas»).
    pub const POR_HDMI: [Fuente; 5] = [
        Fuente::Ps5,
        Fuente::Ps4,
        Fuente::Xbox,
        Fuente::Switch,
        Fuente::Otra,
    ];

    /// Cómo se guarda (`""` para la que no se sabe, que no se guarda).
    pub fn id(self) -> &'static str {
        match self {
            Fuente::Desconocida => "",
            Fuente::Ps5 => "ps5",
            Fuente::Ps4 => "ps4",
            Fuente::Ps3 => "ps3",
            Fuente::Xbox => "xbox",
            Fuente::Switch => "switch",
            Fuente::Otra => "otra",
        }
    }

    /// Lo guardado; lo que no se entiende (de una versión más nueva, por ejemplo) es
    /// [`Fuente::Desconocida`].
    pub fn de(id: &str) -> Fuente {
        let id = id.trim();
        [
            Fuente::Ps5,
            Fuente::Ps4,
            Fuente::Ps3,
            Fuente::Xbox,
            Fuente::Switch,
            Fuente::Otra,
        ]
        .into_iter()
        .find(|f| f.id().eq_ignore_ascii_case(id))
        .unwrap_or_default()
    }

    /// El nombre de la consola («PS5», «Xbox»…), o `None` si no se sabe cuál es.
    pub fn nombre(self) -> Option<&'static str> {
        match self {
            Fuente::Desconocida | Fuente::Otra => None,
            Fuente::Ps5 => Some("PS5"),
            Fuente::Ps4 => Some("PS4"),
            Fuente::Ps3 => Some("PS3"),
            Fuente::Xbox => Some("Xbox"),
            Fuente::Switch => Some("Switch"),
        }
    }

    /// Si puede ser una PS5 o una PS4, las que tienen Remote Play (el control de la PC con la
    /// capturadora va por ahí). Si no se sabe, sí: es lo de antes de elegir la consola.
    pub fn remote_play(self) -> bool {
        matches!(self, Fuente::Desconocida | Fuente::Ps5 | Fuente::Ps4)
    }

    /// La carpeta de las capturas (dentro de Imágenes) y el comienzo del nombre de las capturas
    /// y de los clips sin juego: el nombre de la consola, o «Axolot» para otra. Si no se sabe
    /// cuál es, «PS5», como antes de poder elegirla: las capturas siguen en la misma carpeta.
    pub fn etiqueta_archivos(self) -> &'static str {
        match self {
            Fuente::Desconocida => "PS5",
            f => f.nombre().unwrap_or("Axolot"),
        }
    }
}

/// La fuente de `dispositivo` según `plus/captura_consolas` (sin la clave, o sin ese
/// dispositivo en la lista, [`Fuente::Desconocida`]).
pub fn fuente_de(guardado: &str, dispositivo: &str) -> Fuente {
    let dispositivo = dispositivo.trim();
    lista_ini::leer(guardado)
        .into_iter()
        .find_map(|c| match c.as_slice() {
            [nombre, fuente, ..] if nombre.trim().eq_ignore_ascii_case(dispositivo) => {
                Some(Fuente::de(fuente))
            }
            _ => None,
        })
        .unwrap_or_default()
}

/// `plus/captura_consolas` con `dispositivo` como `fuente` ([`Fuente::Desconocida`] lo saca de
/// la lista). Lo que no se entiende se deja como estaba, por si es de una versión más nueva.
pub fn con_fuente(guardado: &str, dispositivo: &str, fuente: Fuente) -> String {
    let dispositivo = dispositivo.trim();
    let mut lista: Vec<Vec<String>> = lista_ini::leer(guardado)
        .into_iter()
        .filter(|c| {
            c.first()
                .is_none_or(|n| !n.trim().eq_ignore_ascii_case(dispositivo))
        })
        .collect();
    if fuente != Fuente::Desconocida && !dispositivo.is_empty() {
        lista.push(vec![dispositivo.to_owned(), fuente.id().to_owned()]);
    }
    lista_ini::escribir(lista)
}

/// La fuente de `dispositivo` según los ajustes.
pub fn de_ajustes(s: &crate::settings::Settings, dispositivo: &str) -> Fuente {
    fuente_de(&s.plus_captura_consolas(), dispositivo)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lo guardado antes de elegir la consola (sin `plus/captura_consolas`) no dice cuál es,
    /// y lo que no se entiende tampoco.
    #[test]
    fn sin_la_clave_no_se_sabe_como_antes() {
        assert_eq!(fuente_de("", "USB3.0 Capture"), Fuente::Desconocida);
        assert_eq!(fuente_de("basura", "USB3.0 Capture"), Fuente::Desconocida);
        // De una versión más nueva: una fuente que esta no conoce.
        let futuro = lista_ini::escribir([["USB3.0 Capture", "ps2"]]);
        assert_eq!(fuente_de(&futuro, "USB3.0 Capture"), Fuente::Desconocida);
        assert_eq!(Fuente::de(""), Fuente::Desconocida);
        assert_eq!(Fuente::default(), Fuente::Desconocida);
        // Lo que guardó la versión con la PS3 sola se sigue leyendo igual.
        assert_eq!(fuente_de("USB3.0%20Capture+ps3", "USB3.0 Capture"), Fuente::Ps3);
    }

    #[test]
    fn cada_consola_queda_en_su_capturadora() {
        let g = con_fuente("", "USB3.0 Capture", Fuente::Ps3);
        assert!(!g.contains([',', ';', ' ']), "{g}");
        assert_eq!(fuente_de(&g, "usb3.0 capture"), Fuente::Ps3);
        // La otra capturadora no se sabe.
        assert_eq!(fuente_de(&g, "Cam Link 4K"), Fuente::Desconocida);
        let g = con_fuente(&g, "Cam Link 4K", Fuente::Xbox);
        assert_eq!(fuente_de(&g, "Cam Link 4K"), Fuente::Xbox);
        assert_eq!(fuente_de(&g, "USB3.0 Capture"), Fuente::Ps3);
        // Sin repetir, y cambiar de consola la reemplaza.
        let g = con_fuente(&g, "USB3.0 Capture", Fuente::Ps5);
        assert_eq!(lista_ini::leer(&g).len(), 2);
        assert_eq!(fuente_de(&g, "USB3.0 Capture"), Fuente::Ps5);
        // «No se sabe» la saca de la lista.
        let g = con_fuente(&g, "USB3.0 Capture", Fuente::Desconocida);
        let g = con_fuente(&g, "Cam Link 4K", Fuente::Desconocida);
        assert_eq!(g, "");
        // Lo de otras capturadoras (y lo de versiones más nuevas) se respeta.
        let futuro = lista_ini::escribir([["Otra", "ps2"]]);
        let g = con_fuente(&futuro, "USB3.0 Capture", Fuente::Switch);
        assert_eq!(fuente_de(&g, "USB3.0 Capture"), Fuente::Switch);
        assert_eq!(lista_ini::leer(&g)[0], ["Otra", "ps2"]);
        // Sin nombre no se guarda nada.
        assert_eq!(con_fuente("", "  ", Fuente::Ps3), "");
    }

    #[test]
    fn ids_nombres_y_remote_play() {
        let todas = [
            Fuente::Desconocida,
            Fuente::Ps5,
            Fuente::Ps4,
            Fuente::Ps3,
            Fuente::Xbox,
            Fuente::Switch,
            Fuente::Otra,
        ];
        for f in todas {
            assert_eq!(Fuente::de(f.id()), f);
            assert_eq!(Fuente::de(&f.id().to_uppercase()), f);
        }
        assert_eq!(Fuente::Ps5.nombre(), Some("PS5"));
        assert_eq!(Fuente::Otra.nombre(), None);
        assert_eq!(Fuente::Desconocida.nombre(), None);
        let con_rp: Vec<Fuente> = todas.into_iter().filter(|f| f.remote_play()).collect();
        assert_eq!(con_rp, [Fuente::Desconocida, Fuente::Ps5, Fuente::Ps4]);
        assert!(!Fuente::POR_HDMI.contains(&Fuente::Ps3));
        assert!(!Fuente::POR_HDMI.contains(&Fuente::Desconocida));
    }

    /// Las capturas de antes siguen en `Imágenes\PS5`; las de otra consola no dicen «PS5».
    #[test]
    fn carpeta_de_las_capturas() {
        assert_eq!(Fuente::Desconocida.etiqueta_archivos(), "PS5");
        assert_eq!(Fuente::Ps5.etiqueta_archivos(), "PS5");
        assert_eq!(Fuente::Ps3.etiqueta_archivos(), "PS3");
        assert_eq!(Fuente::Xbox.etiqueta_archivos(), "Xbox");
        assert_eq!(Fuente::Otra.etiqueta_archivos(), "Axolot");
    }
}
