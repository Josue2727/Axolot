//! Extra: qué consola es (PS5, PS4, PS3, Xbox One o Xbox Series), con íconos genéricos. La PS3
//! solo llega por la capturadora (ver [`crate::capturadora::Fuente`]).
//!
//! Son siluetas propias, sin logos ni símbolos de ninguna marca, y el modelo siempre se dice
//! con texto al lado (la insignia). Hay dos dibujos por consola:
//!
//! - [`icono_consola`]: ícono de una tinta (24 × 24, como los de [`crate::icons`]) para
//!   etiquetas y listas; toma el color que se le pase.
//! - [`ilustracion_consola`]: dibujo con los colores del tema (`assets/consolas/consolas.svg`,
//!   la misma clase de plantilla que el ajolote, ver [`crate::plantilla_svg`]) para tarjetas.

use chiaki_settings::temas::{self, Tema};
use gpui::{div, px, FontWeight, Hsla, ParentElement as _, Styled as _, StyledImage as _};

use crate::icons;
use crate::plantilla_svg::{self as plantilla, con_luz, mezclar};
use crate::theme;

const PLANTILLA: &str = include_str!("../assets/consolas/consolas.svg");

/// Tipo de consola.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TipoConsola {
    Ps5,
    Ps4,
    /// Extra: por la capturadora (componentes o AV), no por la red.
    Ps3,
    XboxOne,
    XboxSeries,
}

impl TipoConsola {
    pub const TODAS: [TipoConsola; 5] = [
        TipoConsola::Ps5,
        TipoConsola::Ps4,
        TipoConsola::Ps3,
        TipoConsola::XboxOne,
        TipoConsola::XboxSeries,
    ];

    /// PS5 o PS4 según lo que diga chiaki (`Target::is_ps5`, `DiscoveryHost::is_ps5`).
    pub fn playstation(ps5: bool) -> Self {
        if ps5 {
            TipoConsola::Ps5
        } else {
            TipoConsola::Ps4
        }
    }

    /// Nombre del modelo (no se traduce).
    pub fn nombre(self) -> &'static str {
        match self {
            TipoConsola::Ps5 => "PS5",
            TipoConsola::Ps4 => "PS4",
            TipoConsola::Ps3 => "PS3",
            TipoConsola::XboxOne => "Xbox One",
            TipoConsola::XboxSeries => "Xbox Series",
        }
    }

    /// Identificador estable (rutas de assets).
    pub fn id(self) -> &'static str {
        match self {
            TipoConsola::Ps5 => "ps5",
            TipoConsola::Ps4 => "ps4",
            TipoConsola::Ps3 => "ps3",
            TipoConsola::XboxOne => "xbox-one",
            TipoConsola::XboxSeries => "xbox-series",
        }
    }

    /// Ruta del ícono de una tinta (para `svg()` / [`icons::icon`]).
    pub fn ruta_icono(self) -> &'static str {
        match self {
            TipoConsola::Ps5 => icons::paths::CONSOLA_VERTICAL,
            TipoConsola::Ps4 => icons::paths::CONSOLA_PLANA,
            TipoConsola::Ps3 => icons::paths::CONSOLA_CURVA,
            TipoConsola::XboxOne => icons::paths::CONSOLA_CAJA,
            TipoConsola::XboxSeries => icons::paths::CONSOLA_TORRE,
        }
    }

    /// Grupo de la plantilla de ilustraciones.
    fn grupo(self) -> &'static str {
        match self {
            TipoConsola::Ps5 => "vertical",
            TipoConsola::Ps4 => "plana",
            TipoConsola::Ps3 => "curva",
            TipoConsola::XboxOne => "caja",
            TipoConsola::XboxSeries => "torre",
        }
    }
}

/// Ícono de una tinta de la consola, de `tam` px y del color `color`. Va siempre con el nombre
/// del modelo al lado (por ejemplo con [`insignia_consola`]): el dibujo solo no lo dice.
pub fn icono_consola(tipo: TipoConsola, tam: f32, color: Hsla) -> gpui::Svg {
    icons::icon(tipo.ruta_icono(), tam, color)
}

/// Insignia con el ícono y el nombre del modelo («PS5», «Xbox One»…), con los colores del tema.
pub fn insignia_consola(tipo: TipoConsola) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_1()
        .px(px(theme::SP_2))
        .py(px(theme::SP_1))
        .rounded(px(theme::RADIUS_SM))
        .bg(theme::surface2())
        .border_1()
        .border_color(theme::hairline())
        .child(icono_consola(tipo, 14.0, theme::accent_soft()))
        .child(
            div()
                .text_size(px(theme::SIZE_CAPTION))
                .font_weight(FontWeight(theme::WEIGHT_HEADLINE))
                .text_color(theme::text_primary())
                .child(tipo.nombre()),
        )
}

/// Dibujo de la consola con los colores del tema en uso, en una caja de `ancho × alto` px.
pub fn ilustracion_consola(tipo: TipoConsola, ancho: f32, alto: f32) -> gpui::Img {
    let tema = temas::buscar(theme::actual().id);
    gpui::img(gpui::SharedString::from(ruta(tipo, tema, ancho, alto)))
        .w(px(ancho))
        .h(px(alto))
        .flex_none()
        .object_fit(gpui::ObjectFit::Contain)
}

/// Los colores de la plantilla para un tema.
fn colores(tema: &Tema) -> [(&'static str, u32); 8] {
    [
        ("clara", tema.text_primary),
        ("clara-2", tema.text_secondary),
        ("oscura", con_luz(tema.surface2, 0.07)),
        ("oscura-2", tema.surface),
        ("cara", con_luz(tema.surface2, 0.13)),
        (
            "borde",
            mezclar(tema.text_secondary, tema.text_disabled, 0.5),
        ),
        ("luz", tema.accent_soft),
        ("sombra", tema.sidebar),
    ]
}

/// El SVG de la consola listo para rasterizar.
pub fn svg(tipo: TipoConsola, tema: &Tema, ancho: u32, alto: u32) -> String {
    let css = plantilla::estilo(colores(tema));
    plantilla::armar(PLANTILLA, "0 0 120 120", ancho, alto, &css, tipo.grupo())
}

/// Ruta del asset (una por consola, tema y tamaño).
pub fn ruta(tipo: TipoConsola, tema: &Tema, ancho: f32, alto: f32) -> String {
    format!(
        "consolas/{}/{}/{}x{}.svg",
        tipo.id(),
        // Extra: con la huella de los colores en los temas que pueden cambiar (el editor).
        temas::clave_imagen(tema),
        plantilla::px_entero(ancho),
        plantilla::px_entero(alto)
    )
}

/// El SVG de una ruta `consolas/…` (para la fuente de assets), o `None` si no es válida.
pub(crate) fn cargar(ruta: &str) -> Option<Vec<u8>> {
    let mut partes = ruta.strip_prefix("consolas/")?.split('/');
    let id = partes.next()?;
    let tipo = TipoConsola::TODAS.into_iter().find(|t| t.id() == id)?;
    let tema_id = partes.next()?;
    // Extra: también los temas de la comunidad.
    let tema = temas::de_clave_imagen(tema_id)?;
    let (ancho, alto) = plantilla::medida(partes.next()?)?;
    if partes.next().is_some() {
        return None;
    }
    Some(svg(tipo, tema, ancho, alto).into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plantilla_svg::{clases, contraste, guardar_revision, rasterizar};

    #[test]
    fn nombres_e_iconos() {
        assert_eq!(TipoConsola::playstation(true), TipoConsola::Ps5);
        assert_eq!(TipoConsola::playstation(false), TipoConsola::Ps4);
        for (i, t) in TipoConsola::TODAS.iter().enumerate() {
            assert!(!t.nombre().is_empty());
            assert!(
                icons::ICONS.iter().any(|(p, _)| *p == t.ruta_icono()),
                "{t:?}"
            );
            assert!(
                PLANTILLA.contains(&format!("<g id=\"{}\"", t.grupo())),
                "{t:?}"
            );
            for u in &TipoConsola::TODAS[..i] {
                assert_ne!(u.id(), t.id());
                assert_ne!(u.ruta_icono(), t.ruta_icono());
            }
        }
    }

    /// La plantilla trae los colores de Vice y toda clase que usa tiene color.
    #[test]
    fn la_plantilla_esta_completa() {
        let vice = temas::buscar("vice");
        let css = plantilla::estilo(colores(vice));
        assert_eq!(
            // Sin depender del fin de línea con que git dejó el archivo.
            plantilla::estilo_de(PLANTILLA).map(|s| s.replace("\r\n", "\n")),
            Some(css.clone()),
            "el bloque «colores» de consolas.svg debe ser exactamente:\n{css}"
        );
        for c in clases(PLANTILLA) {
            let (_, rol) = c.split_once('-').expect("clase f-/s-/c-");
            assert!(
                colores(vice).iter().any(|(r, _)| *r == rol),
                "la clase {c} no tiene color"
            );
        }
    }

    /// El contorno de la consola y el ícono de la insignia se distinguen del fondo de las
    /// tarjetas (≥ 3:1, WCAG para gráficos) en todos los temas.
    #[test]
    fn se_ven_en_todos_los_temas() {
        for t in temas::TEMAS {
            let borde = colores(t)[5].1;
            for fondo in [t.surface, t.surface2] {
                assert!(contraste(borde, fondo) >= 3.0, "{}: contorno", t.id);
            }
            assert!(
                contraste(t.accent_soft, t.surface2) >= 3.0,
                "{}: ícono",
                t.id
            );
        }
    }

    #[test]
    fn rutas_de_ida_y_vuelta() {
        let neon = temas::buscar("neon");
        let r = ruta(TipoConsola::XboxSeries, neon, 78.0, 112.0);
        assert_eq!(r, "consolas/xbox-series/neon/78x112.svg");
        let s = String::from_utf8(cargar(&r).expect("válida")).unwrap();
        assert!(s.contains("<use href=\"#torre\"/>"));
        assert!(s.contains(&format!(".f-luz{{fill:#{:06X}}}", neon.accent_soft)));
        for mala in [
            "consolas/ps6/neon/78x112.svg",
            "consolas/ps5/nada/78x112.svg",
            "consolas/ps5/neon/78x112",
            "consolas/ps5/neon/78x112.svg/x",
        ] {
            assert!(cargar(mala).is_none(), "{mala}");
        }
    }

    /// Cada consola se dibuja en cada tema, y los íconos de una tinta también se leen.
    #[test]
    fn todas_se_dibujan() {
        for t in temas::TEMAS {
            for tipo in TipoConsola::TODAS {
                let px = rasterizar(&svg(tipo, t, 78, 112), 2.0);
                let opacos = px.pixels().iter().filter(|c| c.alpha() > 200).count();
                assert!(opacos > 2000, "{tipo:?}/{}: casi vacío ({opacos})", t.id);
                guardar_revision(&format!("consola-{}-{}", tipo.id(), t.id), &px);
            }
        }
        for tipo in TipoConsola::TODAS {
            let (_, src) = icons::ICONS
                .iter()
                .find(|(p, _)| *p == tipo.ruta_icono())
                .unwrap();
            let px = rasterizar(src, 2.0);
            assert!(px.pixels().iter().any(|c| c.alpha() > 200), "{tipo:?}");
            guardar_revision(&format!("icono-{}", tipo.id()), &px);
        }
    }
}
