//! Extra: el ajolote de Axolot en SVG, con los colores del tema.
//!
//! El dibujo vive en `assets/mascota/ajolote.svg` (la fuente: se edita con cualquier editor de
//! SVG). Es el mismo personaje de la marca —gorrito de hélice azul, rojo y amarillo y mando entre
//! las manos— y pinta con clases de color (ver [`crate::plantilla_svg`]). Aquí se ponen:
//!
//! - la piel, las branquias y los detalles del color de ajolote elegido en Ajustes › Extras ›
//!   Apariencia, o el del tema ([`chiaki_settings::temas::Tema::ajolote`]);
//! - el mando en los tonos del tema (los del dibujo original, girados al tono de `surface2`);
//! - la luz del mando con el acento del tema.
//!
//! Se sirve como asset `mascota/<pose>/<tema>/<color>/<ancho>x<alto>.svg` (ver
//! [`crate::icons::IconAssets`]). gpui lo rasteriza en segundo plano una vez por ruta y lo guarda
//! en su caché, así que cada combinación de tema, color y tamaño se dibuja una sola vez.

use std::sync::atomic::{AtomicUsize, Ordering};

use chiaki_settings::temas::{self, Tema};
use gpui::{px, Styled as _, StyledImage as _};

use crate::plantilla_svg::{self as plantilla, hex, hsla};

const PLANTILLA: &str = include_str!("../assets/mascota/ajolote.svg");

/// Un color de ajolote (hex `0xRRGGBB`).
#[derive(Debug, PartialEq, Eq)]
pub struct Pelaje {
    /// Valor guardado en `plus/ajolote`.
    pub id: &'static str,
    /// Clave de traducción del nombre.
    pub nombre: &'static str,
    /// Piel iluminada (también el borde claro de pegatina).
    pub piel_alta: u32,
    /// Piel en sombra.
    pub piel_baja: u32,
    /// Sombras de la piel, orificios de la nariz y dedos.
    pub piel_sombra: u32,
    pub vientre: u32,
    pub mejilla: u32,
    /// Branquias: degradado de la base a la punta.
    pub branquia_base: u32,
    pub branquia_medio: u32,
    pub branquia_punta: u32,
    /// Vena clara de las branquias.
    pub vena: u32,
    /// Contorno de todo el dibujo.
    pub contorno: u32,
    /// Halo alrededor de la figura.
    pub halo: u32,
    /// Brillo de color en los ojos.
    pub iris: u32,
}

/// Los colores de ajolote. Cada tema elige el suyo; en Ajustes se puede fijar otro.
#[rustfmt::skip]
pub static PELAJES: &[Pelaje] = &[
    // Leucístico: el ajolote de la marca (paleta «Vice», docs/marca/paleta.md).
    Pelaje {
        id: "rosa", nombre: "mascot.pink",
        piel_alta: 0xFFCFE3, piel_baja: 0xFF8CC0, piel_sombra: 0xD63D86, vientre: 0xFFE3EF,
        mejilla: 0xFF4F9A, branquia_base: 0xE0287F, branquia_medio: 0xFF4F9A, branquia_punta: 0xFF9F45,
        vena: 0xFFD9B0, contorno: 0x2B0F3F, halo: 0xFF4F9A, iris: 0x8B5CF6,
    },
    // Cobalto con branquias doradas.
    Pelaje {
        id: "azul", nombre: "mascot.blue",
        piel_alta: 0xCFE4FF, piel_baja: 0x72A8FF, piel_sombra: 0x2F62D9, vientre: 0xE6F0FF,
        mejilla: 0xFF7FB6, branquia_base: 0xD9730F, branquia_medio: 0xF5B731, branquia_punta: 0xFFE38A,
        vena: 0xFFF4CC, contorno: 0x0E1C4A, halo: 0x5B8CFF, iris: 0x3B82F6,
    },
    // Verde jade con branquias coral (de los canales de Xochimilco).
    Pelaje {
        id: "jade", nombre: "mascot.jade",
        piel_alta: 0xC9F5E4, piel_baja: 0x5FD6B0, piel_sombra: 0x1C9A78, vientre: 0xE3FBF1,
        mejilla: 0xFF8FA8, branquia_base: 0xE0336F, branquia_medio: 0xFF6F8E, branquia_punta: 0xFFB070,
        vena: 0xFFE0C2, contorno: 0x0A2E27, halo: 0x3FD9B0, iris: 0x14B8A6,
    },
    // Lavanda con branquias de neón (magenta a turquesa).
    Pelaje {
        id: "lavanda", nombre: "mascot.lavender",
        piel_alta: 0xEADFFF, piel_baja: 0xB596FF, piel_sombra: 0x6E45D9, vientre: 0xF4EEFF,
        mejilla: 0xFF7FCF, branquia_base: 0x9D2BE0, branquia_medio: 0xE04FD0, branquia_punta: 0x4FE3F5,
        vena: 0xD9FBFF, contorno: 0x1D0E42, halo: 0xA57BFF, iris: 0x22D3EE,
    },
    // Albino dorado con branquias rojo naranja.
    Pelaje {
        id: "dorado", nombre: "mascot.golden",
        piel_alta: 0xFFF0C2, piel_baja: 0xFFC453, piel_sombra: 0xD9850F, vientre: 0xFFF7DC,
        mejilla: 0xFF8A6B, branquia_base: 0xD9361E, branquia_medio: 0xFF6B3D, branquia_punta: 0xFFB14A,
        vena: 0xFFE6B8, contorno: 0x3B1D05, halo: 0xFFB35C, iris: 0xF97316,
    },
    // Albino blanco con branquias rojas.
    Pelaje {
        id: "blanco", nombre: "mascot.white",
        piel_alta: 0xFFFFFF, piel_baja: 0xE6E1F0, piel_sombra: 0x9F96BC, vientre: 0xFFFFFF,
        mejilla: 0xFFA3C4, branquia_base: 0xD61F45, branquia_medio: 0xFF5470, branquia_punta: 0xFF9CA8,
        vena: 0xFFE3E8, contorno: 0x2A2140, halo: 0xF0EBFF, iris: 0xFF5C8A,
    },
];

impl Pelaje {
    fn roles(&self) -> [(&'static str, u32); 12] {
        [
            ("piel-alta", self.piel_alta),
            ("piel-baja", self.piel_baja),
            ("piel-sombra", self.piel_sombra),
            ("vientre", self.vientre),
            ("mejilla", self.mejilla),
            ("branquia-base", self.branquia_base),
            ("branquia-medio", self.branquia_medio),
            ("branquia-punta", self.branquia_punta),
            ("vena", self.vena),
            ("contorno", self.contorno),
            ("halo", self.halo),
            ("iris", self.iris),
        ]
    }
}

/// El mando tal como está dibujado (sobre el `surface2` de Vice, [`SUPERFICIE_VICE`]). Para
/// otro tema se gira al tono de su `surface2` y se ajusta la saturación en proporción.
#[rustfmt::skip]
const MANDO: &[(&str, u32)] = &[
    ("mando-a", 0x4A3BA2), ("mando-b", 0x33287E), ("mando-c", 0x1E1650),
    ("mando-sombra", 0x07041A), ("mando-brillo", 0xC9B8FF), ("mando-panel", 0x8B78F0),
    ("gatillo-a", 0x6656B8), ("gatillo-b", 0x2C2268),
    ("hueco-a", 0x0E0A22), ("hueco-b", 0x1E1748), ("hueco-luz", 0x9C8AF0), ("hueco-borde", 0x6A58C8),
    ("cruz-a", 0xF2EDFF), ("cruz-b", 0xAE9CEB), ("flecha", 0x7E6BD0),
    ("palanca-a", 0x7766D2), ("palanca-b", 0x2A2068), ("tapa-a", 0x271E62), ("tapa-b", 0x6A59C6),
    ("estrias", 0xA898F5), ("menu-a", 0xD9CCFF), ("centro-a", 0x2A2068), ("centro-b", 0x120C2A),
];

/// `surface2` del tema para el que está dibujado el mando.
const SUPERFICIE_VICE: u32 = 0x211947;

/// Un color del mando llevado al tono del tema.
fn al_tono(v: u32, tema: &Tema) -> u32 {
    if tema.surface2 == SUPERFICIE_VICE {
        return v;
    }
    let (base, t, c) = (hsla(SUPERFICIE_VICE), hsla(tema.surface2), hsla(v));
    hex(gpui::Hsla {
        h: (t.h + (c.h - base.h)).rem_euclid(1.0),
        s: (c.s * t.s / base.s).clamp(0.0, 1.0),
        ..c
    })
}

/// Qué parte del ajolote se dibuja.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pose {
    /// Entero, con el mando (bienvenida, Inicio).
    Cuerpo,
    /// La cabeza con el gorrito (barra lateral, muestras de color).
    Cabeza,
    /// La cabeza sola, sin el gorrito (uno de los íconos de perfil).
    SinGorro,
}

impl Pose {
    pub const TODAS: [Pose; 3] = [Pose::Cuerpo, Pose::Cabeza, Pose::SinGorro];

    pub(crate) fn id(self) -> &'static str {
        match self {
            Pose::Cuerpo => "cuerpo",
            Pose::Cabeza => "cabeza",
            Pose::SinGorro => "sin-gorro",
        }
    }

    /// Grupo de la plantilla.
    fn grupo(self) -> &'static str {
        match self {
            Pose::Cuerpo => "cuerpo",
            Pose::Cabeza => "cabeza-gorro",
            Pose::SinGorro => "cabeza",
        }
    }

    /// Caja (viewBox) con el dibujo y su halo.
    fn caja(self) -> &'static str {
        match self {
            Pose::Cuerpo => "80 46 896 990",
            Pose::Cabeza => "-552 -452 1104 726",
            Pose::SinGorro => "-552 -421 1104 695",
        }
    }
}

/// Color elegido en `plus/ajolote` (índice en [`PELAJES`]); `usize::MAX` = el del tema.
static ELEGIDO: AtomicUsize = AtomicUsize::new(usize::MAX);

/// Extra: ¿el ajolote sale en las pantallas vacías y de carga? (`plus/inicio_ajolote`).
static EN_PANTALLAS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// ¿Se dibuja el ajolote grande en las pantallas vacías y de carga?
pub fn en_pantallas() -> bool {
    EN_PANTALLAS.load(Ordering::Relaxed)
}

/// Lo cambia Ajustes › Apariencia (y se lee al abrir y al cambiar de perfil).
pub fn en_pantallas_fijar(si: bool) {
    EN_PANTALLAS.store(si, Ordering::Relaxed);
}

/// Valor del selector para «Según el tema» (en el INI queda vacío).
pub const SEGUN_TEMA: &str = "tema";

/// El color de ajolote `id`; uno desconocido da el primero.
pub fn buscar(id: &str) -> &'static Pelaje {
    PELAJES
        .iter()
        .find(|p| p.id.eq_ignore_ascii_case(id.trim()))
        .unwrap_or(&PELAJES[0])
}

/// Fija el color de ajolote por su id; vacío, [`SEGUN_TEMA`] o uno desconocido = el del tema.
/// Se ve en el siguiente repintado.
pub fn usar(id: &str) {
    let i = PELAJES
        .iter()
        .position(|p| p.id.eq_ignore_ascii_case(id.trim()))
        .unwrap_or(usize::MAX);
    ELEGIDO.store(i, Ordering::Relaxed);
}

/// El color fijado en Ajustes, o `None` si va con el tema.
pub fn elegido() -> Option<&'static Pelaje> {
    PELAJES.get(ELEGIDO.load(Ordering::Relaxed))
}

/// Valor del selector de Ajustes: el id elegido o [`SEGUN_TEMA`].
pub fn elegido_id() -> &'static str {
    elegido().map_or(SEGUN_TEMA, |p| p.id)
}

/// El color con el que se dibuja el ajolote en el tema `tema`.
pub fn pelaje_de(tema: &Tema) -> &'static Pelaje {
    elegido().unwrap_or_else(|| buscar(tema.ajolote))
}

/// El tema en uso, con sus colores en hex.
pub(crate) fn tema_actual() -> &'static Tema {
    temas::buscar(crate::theme::actual().id)
}

/// Los colores de la plantilla para un tema y un color de ajolote.
fn colores(tema: &Tema, pelaje: &Pelaje) -> Vec<(&'static str, u32)> {
    let mut v: Vec<(&'static str, u32)> = pelaje.roles().to_vec();
    v.extend(MANDO.iter().map(|&(rol, c)| (rol, al_tono(c, tema))));
    v.push(("luz", tema.accent_soft));
    v.push(("luz-halo", tema.accent));
    v.push(("acento", tema.accent_soft));
    v
}

/// El SVG del ajolote listo para rasterizar: `ancho × alto` px (el dibujo, centrado).
pub fn svg(pose: Pose, tema: &Tema, pelaje: &Pelaje, ancho: u32, alto: u32) -> String {
    let css = plantilla::estilo(colores(tema, pelaje));
    plantilla::armar(PLANTILLA, pose.caja(), ancho, alto, &css, pose.grupo())
}

/// Ruta del asset (una por pose, tema, color y tamaño).
pub fn ruta(pose: Pose, tema: &Tema, pelaje: &Pelaje, ancho: f32, alto: f32) -> String {
    format!(
        "mascota/{}/{}/{}/{}x{}.svg",
        pose.id(),
        tema.id,
        pelaje.id,
        plantilla::px_entero(ancho),
        plantilla::px_entero(alto)
    )
}

/// Caja del ajolote del menú (la cabeza, en la barra lateral) y del de Inicio (el cuerpo, con Inicio
/// vacío), en px. Se precargan al abrir (ver `precargar_primera_pantalla`).
pub const TAM_MENU: (f32, f32) = (52.0, 34.0);
pub const TAM_INICIO: (f32, f32) = (150.0, 150.0);

/// El ajolote del tema en uso (y del color elegido), en una caja de `ancho × alto` px.
pub fn imagen(pose: Pose, ancho: f32, alto: f32) -> gpui::Img {
    imagen_de(pose, tema_actual(), ancho, alto)
}

/// El ajolote como se vería con el tema `tema` (para las muestras de los temas).
pub fn imagen_de(pose: Pose, tema: &Tema, ancho: f32, alto: f32) -> gpui::Img {
    imagen_con(pose, tema, pelaje_de(tema), ancho, alto)
}

/// El ajolote con un tema y un color concretos.
pub fn imagen_con(pose: Pose, tema: &Tema, pelaje: &Pelaje, ancho: f32, alto: f32) -> gpui::Img {
    gpui::img(gpui::SharedString::from(ruta(
        pose, tema, pelaje, ancho, alto,
    )))
    .w(px(ancho))
    .h(px(alto))
    .flex_none()
    .object_fit(gpui::ObjectFit::Contain)
}

/// El SVG de una ruta `mascota/…` (para la fuente de assets), o `None` si no es válida.
pub(crate) fn cargar(ruta: &str) -> Option<Vec<u8>> {
    let mut partes = ruta.strip_prefix("mascota/")?.split('/');
    let pose_id = partes.next()?;
    let pose = Pose::TODAS.into_iter().find(|p| p.id() == pose_id)?;
    let tema_id = partes.next()?;
    // Extra: también los temas de la comunidad.
    let tema = temas::encontrar(tema_id)?;
    let pelaje_id = partes.next()?;
    let pelaje = PELAJES.iter().find(|p| p.id == pelaje_id)?;
    let (ancho, alto) = plantilla::medida(partes.next()?)?;
    if partes.next().is_some() {
        return None;
    }
    Some(svg(pose, tema, pelaje, ancho, alto).into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plantilla_svg::{clases, contraste, guardar_revision, rasterizar};

    #[test]
    fn cada_tema_tiene_su_ajolote() {
        for t in temas::TEMAS {
            assert!(
                PELAJES.iter().any(|p| p.id == t.ajolote),
                "{}: el ajolote «{}» no está en PELAJES",
                t.id,
                t.ajolote
            );
        }
        // Los temas de la comunidad eligen entre los mismos (`ajolote = "…"`).
        let ids: Vec<&str> = PELAJES.iter().map(|p| p.id).collect();
        assert_eq!(ids, temas::comunidad::AJOLOTES);
        for (i, p) in PELAJES.iter().enumerate() {
            assert!(
                PELAJES[..i].iter().all(|q| q.id != p.id),
                "{} repetido",
                p.id
            );
            assert_ne!(p.id, SEGUN_TEMA);
            assert_ne!(
                chiaki_i18n::t(p.nombre),
                p.nombre,
                "falta {} en locales/en",
                p.nombre
            );
        }
    }

    #[test]
    fn elegir_color() {
        // Un solo test toca el color global (los tests corren en paralelo).
        assert_eq!(elegido_id(), SEGUN_TEMA);
        let vice = temas::buscar("vice");
        assert_eq!(pelaje_de(vice).id, "rosa");
        usar("Jade");
        assert_eq!(elegido_id(), "jade");
        assert_eq!(pelaje_de(vice).id, "jade");
        usar(SEGUN_TEMA);
        assert_eq!(elegido(), None);
        usar("");
        assert_eq!(pelaje_de(temas::buscar("grafito")).id, "dorado");
        assert_eq!(buscar("no-existe").id, PELAJES[0].id);
    }

    /// La plantilla trae los colores de Vice (así se ve igual al abrirla) y toda clase que usa
    /// tiene color.
    #[test]
    fn la_plantilla_esta_completa() {
        let vice = temas::buscar("vice");
        let css = plantilla::estilo(colores(vice, buscar("rosa")));
        assert_eq!(
            // Sin depender del fin de línea con que git dejó el archivo.
            plantilla::estilo_de(PLANTILLA).map(|s| s.replace("\r\n", "\n")),
            Some(css.clone()),
            "el bloque «colores» de ajolote.svg debe ser exactamente:\n{css}"
        );
        for c in clases(PLANTILLA) {
            let (_, rol) = c.split_once('-').expect("clase f-/s-/c-/fl-");
            assert!(
                colores(vice, &PELAJES[0]).iter().any(|(r, _)| *r == rol),
                "la clase {c} no tiene color"
            );
        }
        for p in Pose::TODAS {
            assert!(
                PLANTILLA.contains(&format!("<g id=\"{}\">", p.grupo())),
                "{p:?}"
            );
        }
    }

    /// El borde claro de la figura (la piel iluminada) se distingue de todos los fondos.
    #[test]
    fn se_ve_sobre_todos_los_temas() {
        for t in temas::TEMAS {
            for p in PELAJES {
                for fondo in [t.bg, t.sidebar, t.surface, t.surface2] {
                    let c = contraste(p.piel_alta, fondo);
                    assert!(c >= 3.0, "{} sobre {}: {c:.1}", p.id, t.id);
                }
            }
        }
    }

    #[test]
    fn rutas_de_ida_y_vuelta() {
        let vice = temas::buscar("vice");
        let r = ruta(Pose::Cabeza, vice, buscar("azul"), 64.0, 40.4);
        assert_eq!(r, "mascota/cabeza/vice/azul/64x40.svg");
        let svg = String::from_utf8(cargar(&r).expect("ruta válida")).unwrap();
        assert!(svg.contains("viewBox=\"-552 -452 1104 726\" width=\"64\" height=\"40\""));
        assert!(svg.contains("<use href=\"#cabeza-gorro\""));
        assert!(svg.contains(".f-piel-alta{fill:#CFE4FF}"));
        for mala in [
            "mascota/cabeza/vice/azul/64x40.png",
            "mascota/pie/vice/azul/64x40.svg",
            "mascota/cabeza/nada/azul/64x40.svg",
            "mascota/cabeza/vice/verde/64x40.svg",
            "mascota/cabeza/vice/azul/64x40.svg/más",
            "images/cabeza.png",
        ] {
            assert!(cargar(mala).is_none(), "{mala}");
        }
    }

    /// Las variantes se leen y se dibujan con resvg, como en gpui, y la piel sale del color
    /// pedido. Se prueban las dos poses con el ajolote de cada tema y cada color sobre un tema; con
    /// `AXOLOT_SVG_PNG=<carpeta>` se dibujan todas las combinaciones (pose × tema × color) y quedan
    /// los PNG para revisarlos (en debug tarda unos minutos).
    #[test]
    fn todas_las_variantes_se_dibujan() {
        let todas = std::env::var_os("AXOLOT_SVG_PNG").is_some();
        let piel = |p: &Pelaje| plantilla::mezclar(p.piel_alta, p.piel_baja, 0.5);
        let dist = |a: u32, b: [u8; 3]| {
            let c = |d: u32, x: u8| ((a >> d) & 0xFF) as i32 - i32::from(x);
            c(16, b[0]).pow(2) + c(8, b[1]).pow(2) + c(0, b[2]).pow(2)
        };
        for t in temas::TEMAS {
            for p in PELAJES {
                if !todas && p.id != t.ajolote && t.id != "vice" {
                    continue;
                }
                for pose in Pose::TODAS {
                    if !todas && pose == Pose::Cuerpo && p.id != t.ajolote {
                        continue;
                    }
                    let (w, h) = match pose {
                        Pose::Cuerpo => (190, 210),
                        Pose::Cabeza => (128, 84),
                        Pose::SinGorro => (128, 81),
                    };
                    let px = rasterizar(&svg(pose, t, p, w, h), 2.0);
                    assert_eq!((px.width(), px.height()), (w * 2, h * 2));
                    let opacos = px.pixels().iter().filter(|c| c.alpha() > 200).count();
                    let total = px.pixels().len();
                    assert!(
                        opacos * 4 > total,
                        "{pose:?}/{}/{}: casi vacío ({opacos} de {total})",
                        t.id,
                        p.id
                    );
                    guardar_revision(&format!("ajolote-{}-{}-{}", pose.id(), t.id, p.id), &px);
                }
                // Lado izquierdo de la cara, en (−240, 0) del dibujo de la cabeza (a 0,25 px por
                // unidad desde la esquina −552, −452): la piel más parecida debe ser la pedida.
                let px = rasterizar(&svg(Pose::Cabeza, t, p, 276, 182), 1.0);
                let c = px.pixel(78, 113).expect("dentro").demultiply();
                let rgb = [c.red(), c.green(), c.blue()];
                let cercano = PELAJES.iter().min_by_key(|q| dist(piel(q), rgb)).unwrap();
                assert_eq!(cercano.id, p.id, "{}: la piel salió {rgb:?}", t.id);
            }
        }
    }
}
