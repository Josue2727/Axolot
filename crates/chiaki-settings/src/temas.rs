//! Colores de los temas de Axolot (Ajustes → Extras → Apariencia → Tema de color), en hex
//! `0xRRGGBB`. Los usan la ventana principal (`chiaki-ui`, `theme.rs`) y el menú del visor de
//! capturadora (`chiaki-captura`), que así siguen el mismo tema. El tema elegido se guarda en
//! `plus/tema`.
//!
//! Además de los integrados ([`TEMAS`]) están los de la comunidad: archivos `.toml` de la carpeta
//! `temas` que se leen al arrancar ([`comunidad`], docs/TEMAS.md).

use std::path::Path;
use std::sync::{PoisonError, RwLock};

// Extra: colores escritos de muchas formas (editor de paletas y `.toml`).
pub mod color;
pub mod comunidad;

/// Colores de un tema.
#[derive(Debug, PartialEq, Eq)]
pub struct Tema {
    pub id: &'static str,
    /// Clave de traducción del nombre (`theme.vice`…); en los de la comunidad, el nombre tal cual.
    pub nombre: &'static str,
    pub bg: u32,
    pub sidebar: u32,
    pub surface: u32,
    pub surface2: u32,
    pub accent: u32,
    /// Texto e íconos sobre el acento (botones principales, la sección activa, la fila elegida).
    pub accent_text: u32,
    pub accent_soft: u32,
    pub text_primary: u32,
    pub text_secondary: u32,
    pub text_disabled: u32,
    pub success: u32,
    pub warn: u32,
    pub danger: u32,
    pub info: u32,
    /// Color del ajolote de este tema (id de `chiaki_ui::mascota::PELAJES`), salvo que se elija
    /// otro en `plus/ajolote`. Extra: en los de la comunidad también
    /// [`comunidad::AJOLOTE_ACENTO`] (sale del acento) o un color libre (`#rrggbb`).
    pub ajolote: &'static str,
    /// `None` en los integrados.
    pub comunidad: Option<Comunidad>,
}

/// Lo propio de un tema de la comunidad.
#[derive(Debug, PartialEq, Eq)]
pub struct Comunidad {
    /// Quién lo hizo (puede quedar vacío).
    pub autor: &'static str,
    /// El `.toml` del que se leyó.
    pub archivo: &'static Path,
    /// Imagen de fondo de Inicio junto al archivo, ya comprobada.
    pub fondo: Option<&'static Path>,
    /// Extra (extensiones): el id de la extensión que lo trae; `None` en los de la carpeta de
    /// temas. Su `id` es entonces `<extensión>:<tema>`.
    pub extension: Option<&'static str>,
}

/// Los temas. El primero es el de por defecto. `accent_text` se lee sobre el acento con contraste
/// ≥ 4,5:1; en Azulejo, el diseño original, es negro, como sus botones de siempre.
#[rustfmt::skip]
pub const TEMAS: &[Tema] = &[
    // Atardecer de Florida: noche índigo, rosa ajolote y amarillo (la marca de Axolot). Los
    // colores son los de la maqueta del rediseño: el rosa con texto oscuro y el amarillo de las
    // etiquetas y «En reposo».
    Tema {
        id: "vice", nombre: "theme.vice",
        bg: 0x0D0A1F, sidebar: 0x08061A, surface: 0x161130, surface2: 0x211947,
        accent: 0xFF4F9A, accent_text: 0x0D0A1F, accent_soft: 0xFF8CC0,
        text_primary: 0xF3EEFF, text_secondary: 0xB6A9D6, text_disabled: 0x6E6390,
        success: 0x3DD68C, warn: 0xFFD36E, danger: 0xFF5C6C, info: 0x22D3EE,
        ajolote: "rosa", comunidad: None,
    },
    // El diseño original de chiaki-rust (navy y azul).
    Tema {
        id: "azulejo", nombre: "theme.azulejo",
        bg: 0x070A12, sidebar: 0x05070D, surface: 0x0D1120, surface2: 0x151B2E,
        accent: 0x3D6BFF, accent_text: 0x000000, accent_soft: 0x6E9BFF,
        text_primary: 0xEAECF2, text_secondary: 0x98A1B3, text_disabled: 0x5A6272,
        success: 0x3DD68C, warn: 0xF0B35A, danger: 0xFF6161, info: 0x7DA7FF,
        ajolote: "azul", comunidad: None,
    },
    Tema {
        id: "xochimilco", nombre: "theme.xochimilco",
        bg: 0x06110F, sidebar: 0x040C0A, surface: 0x0C1C19, surface2: 0x132925,
        accent: 0x0C7C62, accent_text: 0xE8F5F1, accent_soft: 0x5FE0BD,
        text_primary: 0xE8F5F1, text_secondary: 0x9DB8B0, text_disabled: 0x577069,
        success: 0x4ADE80, warn: 0xF0B35A, danger: 0xFF6B6B, info: 0x5EC8F2,
        ajolote: "jade", comunidad: None,
    },
    Tema {
        id: "neon", nombre: "theme.neon",
        bg: 0x0A0716, sidebar: 0x06040F, surface: 0x130E26, surface2: 0x1C1538,
        accent: 0x723FFF, accent_text: 0xEEEAFE, accent_soft: 0xB79BFF,
        text_primary: 0xEEEAFE, text_secondary: 0xA9A1C8, text_disabled: 0x615A80,
        success: 0x3DD68C, warn: 0xF0B35A, danger: 0xFF6161, info: 0x22D3EE,
        ajolote: "lavanda", comunidad: None,
    },
    Tema {
        id: "grafito", nombre: "theme.grafito",
        bg: 0x0B0B0D, sidebar: 0x070708, surface: 0x141417, surface2: 0x1D1D21,
        accent: 0xBE3F0C, accent_text: 0xEDEDF0, accent_soft: 0xFFB27A,
        text_primary: 0xEDEDF0, text_secondary: 0xA1A1AA, text_disabled: 0x5F5F66,
        success: 0x3DD68C, warn: 0xF5B544, danger: 0xFF6161, info: 0x7DA7FF,
        ajolote: "dorado", comunidad: None,
    },
    // Azul profundo con acento azul y texto blanco.
    Tema {
        id: "azul_clasico", nombre: "theme.azul_clasico",
        bg: 0x050A14, sidebar: 0x03060D, surface: 0x0B1526, surface2: 0x122038,
        accent: 0x0070D1, accent_text: 0xFFFFFF, accent_soft: 0x5AA9FF,
        text_primary: 0xEEF4FF, text_secondary: 0x9FB2D0, text_disabled: 0x56657F,
        success: 0x3DD68C, warn: 0xF0B35A, danger: 0xFF6161, info: 0x7FC8FF,
        ajolote: "azul", comunidad: None,
    },
    // Verde sobre casi negro.
    Tema {
        id: "verde_consola", nombre: "theme.verde_consola",
        bg: 0x070D07, sidebar: 0x040804, surface: 0x0E180E, surface2: 0x152415,
        accent: 0x107C10, accent_text: 0xFFFFFF, accent_soft: 0x7FD35A,
        text_primary: 0xEFF7EE, text_secondary: 0xA4B9A2, text_disabled: 0x5A6B58,
        success: 0x4ADE80, warn: 0xF5C044, danger: 0xFF6B5E, info: 0x5EC8F2,
        ajolote: "jade", comunidad: None,
    },
    // Rojo vivo sobre granate oscuro.
    Tema {
        id: "rojo_portatil", nombre: "theme.rojo_portatil",
        bg: 0x120708, sidebar: 0x0C0405, surface: 0x1E0D0F, surface2: 0x2B1316,
        accent: 0xE60012, accent_text: 0xFFFFFF, accent_soft: 0xFF7A80,
        text_primary: 0xFFF0F0, text_secondary: 0xC9A6A8, text_disabled: 0x7A5C5F,
        success: 0x3DD68C, warn: 0xFFB547, danger: 0xFF6B6B, info: 0x6EC6FF,
        ajolote: "rosa", comunidad: None,
    },
    // Pantalla monocroma verde de 8 bits: acento claro con texto oscuro.
    Tema {
        id: "retro", nombre: "theme.retro",
        bg: 0x0F1A0A, sidebar: 0x0A1206, surface: 0x172610, surface2: 0x213417,
        accent: 0x9BBC0F, accent_text: 0x0F380F, accent_soft: 0xC5DE5A,
        text_primary: 0xE9F5C8, text_secondary: 0xA9BC86, text_disabled: 0x637550,
        success: 0x7EE081, warn: 0xE8C547, danger: 0xFF6F59, info: 0x7FD7E8,
        ajolote: "jade", comunidad: None,
    },
    // Noche de ciudad: amarillo eléctrico con texto oscuro y cian.
    Tema {
        id: "ciudad", nombre: "theme.ciudad",
        bg: 0x0A0A0F, sidebar: 0x060609, surface: 0x14141C, surface2: 0x1E1E2A,
        accent: 0xFCEE0A, accent_text: 0x0A0A0F, accent_soft: 0x00F0FF,
        text_primary: 0xF4F4F8, text_secondary: 0xA8A8BC, text_disabled: 0x5C5C70,
        success: 0x2EE6A6, warn: 0xFF9F1C, danger: 0xFF3864, info: 0x4DD9FF,
        ajolote: "dorado", comunidad: None,
    },
    // Rojo sangre y azul hielo sobre piedra oscura.
    Tema {
        id: "nordico", nombre: "theme.nordico",
        bg: 0x0D0B0B, sidebar: 0x080707, surface: 0x181414, surface2: 0x231C1C,
        accent: 0xB3261E, accent_text: 0xFFFFFF, accent_soft: 0x9AD1F5,
        text_primary: 0xF5EFEC, text_secondary: 0xBBAFA9, text_disabled: 0x6F6461,
        success: 0x6FCF97, warn: 0xE8B04B, danger: 0xFF6A5C, info: 0x7CC4F0,
        ajolote: "blanco", comunidad: None,
    },
    // Verde oliva y bronce: acento con texto oscuro.
    Tema {
        id: "espartano", nombre: "theme.espartano",
        bg: 0x0B0E0A, sidebar: 0x070906, surface: 0x151A13, surface2: 0x1F261C,
        accent: 0x6B8E23, accent_text: 0x0B0E0A, accent_soft: 0xF2B33D,
        text_primary: 0xF1F3EC, text_secondary: 0xA9B09F, text_disabled: 0x646B5C,
        success: 0x6FD08C, warn: 0xFFB547, danger: 0xFF6B57, info: 0x7DB9E8,
        ajolote: "dorado", comunidad: None,
    },
    // Azul eléctrico y amarillo.
    Tema {
        id: "velocidad", nombre: "theme.velocidad",
        bg: 0x060A1A, sidebar: 0x040712, surface: 0x0C1430, surface2: 0x131E44,
        accent: 0x1E5BFF, accent_text: 0xFFFFFF, accent_soft: 0xFFC400,
        text_primary: 0xEEF2FF, text_secondary: 0xA2AED6, text_disabled: 0x5A6488,
        success: 0x3DD68C, warn: 0xFFB020, danger: 0xFF5468, info: 0x5CC8FF,
        ajolote: "azul", comunidad: None,
    },
    // Oro viejo y pergamino: acento con texto oscuro.
    Tema {
        id: "dorado", nombre: "theme.dorado",
        bg: 0x0C0B08, sidebar: 0x080705, surface: 0x17150F, surface2: 0x221F16,
        accent: 0xC9A54C, accent_text: 0x0C0B08, accent_soft: 0xE8D9A8,
        text_primary: 0xF3EFE4, text_secondary: 0xB4AC97, text_disabled: 0x6E6858,
        success: 0x8FD694, warn: 0xE8B04B, danger: 0xFF6B5B, info: 0x8EC5E8,
        ajolote: "dorado", comunidad: None,
    },
    // Noche de bosque con luz cian: acento con texto oscuro.
    Tema {
        id: "espiritu", nombre: "theme.espiritu",
        bg: 0x050B14, sidebar: 0x03070D, surface: 0x0A1626, surface2: 0x10203A,
        accent: 0x38D6F0, accent_text: 0x050B14, accent_soft: 0xA8F0FF,
        text_primary: 0xEAF6FF, text_secondary: 0x9DB4CC, text_disabled: 0x55667D,
        success: 0x5EE6A8, warn: 0xF5C26B, danger: 0xFF6F8A, info: 0x7FD8FF,
        ajolote: "lavanda", comunidad: None,
    },
];

/// Los temas de la comunidad cargados, en el orden de sus archivos.
static DE_LA_COMUNIDAD: RwLock<Vec<&'static Tema>> = RwLock::new(Vec::new());

/// Cambia los temas de la comunidad por `temas` (ver [`comunidad::cargar`]).
fn registrar(temas: Vec<&'static Tema>) {
    *DE_LA_COMUNIDAD
        .write()
        .unwrap_or_else(PoisonError::into_inner) = temas;
}

/// Los temas de la comunidad cargados.
pub fn de_la_comunidad() -> Vec<&'static Tema> {
    DE_LA_COMUNIDAD
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// Extra (extensiones): los temas de las extensiones activas, en su orden. Los registra
/// `chiaki-extensiones` al arrancar y al instalar, activar o quitar una.
static DE_EXTENSIONES: RwLock<Vec<&'static Tema>> = RwLock::new(Vec::new());

/// Cambia los temas de las extensiones por `temas` (sus ids llevan el de la extensión delante,
/// `<extensión>:<tema>`, así que no chocan con los de la carpeta de temas).
pub fn registrar_de_extensiones(temas: Vec<&'static Tema>) {
    *DE_EXTENSIONES
        .write()
        .unwrap_or_else(PoisonError::into_inner) = temas;
}

/// Los temas de las extensiones activas.
pub fn de_extensiones() -> Vec<&'static Tema> {
    DE_EXTENSIONES
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// Todos los temas: los integrados y, detrás, los de la comunidad y los de las extensiones.
pub fn todos() -> Vec<&'static Tema> {
    TEMAS
        .iter()
        .chain(de_la_comunidad())
        .chain(de_extensiones())
        .collect()
}

/// Extra (editor de paletas): id del tema que se está editando, para su vista previa (el ajolote
/// con esos colores). Ningún otro tema puede tenerlo: los ids empiezan con letra o número.
pub const ID_BORRADOR: &str = "_editor";

/// Extra: el tema que se está editando (ver [`fijar_borrador`]).
static BORRADOR: RwLock<Option<&'static Tema>> = RwLock::new(None);

/// Extra (editor de paletas): fija (o quita) el tema que se está editando. Se encuentra por
/// [`ID_BORRADOR`] pero no sale en [`todos`].
pub fn fijar_borrador(t: Option<&'static Tema>) {
    *BORRADOR.write().unwrap_or_else(PoisonError::into_inner) = t;
}

/// El tema `id` (sin distinguir mayúsculas), integrado, de la comunidad o de una extensión.
pub fn encontrar(id: &str) -> Option<&'static Tema> {
    let id = id.trim();
    TEMAS
        .iter()
        .find(|t| t.id.eq_ignore_ascii_case(id))
        .or_else(|| {
            de_la_comunidad()
                .into_iter()
                .chain(de_extensiones())
                .find(|t| t.id.eq_ignore_ascii_case(id))
        })
        .or_else(|| {
            BORRADOR
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .filter(|t| t.id == id)
        })
}

/// Extra: un resumen de los colores (y el ajolote) de un tema. Va en la ruta de las imágenes que
/// se dibujan con ellos (el ajolote, las consolas): gpui las guarda por ruta, y un tema cambiado
/// en el editor tiene el mismo id pero otros colores.
pub fn huella(t: &Tema) -> u32 {
    let mut h: u32 = 0x811C_9DC5;
    let colores = comunidad::colores_de(t);
    let bytes = colores
        .iter()
        .flat_map(|c| c.to_le_bytes())
        .chain(t.ajolote.bytes());
    for b in bytes {
        h = (h ^ u32::from(b)).wrapping_mul(0x0100_0193);
    }
    h
}

/// Extra: cómo se nombra el tema en la ruta de una imagen: el id en los integrados y el id con
/// la [`huella`] en los demás (que pueden cambiar sin cambiar de id). Ver [`de_clave_imagen`].
pub fn clave_imagen(t: &Tema) -> String {
    if TEMAS.iter().any(|b| std::ptr::eq(b, t)) {
        t.id.to_owned()
    } else {
        format!("{}~{:08x}", t.id, huella(t))
    }
}

/// Extra: el tema de una [`clave_imagen`].
pub fn de_clave_imagen(clave: &str) -> Option<&'static Tema> {
    encontrar(clave.split('~').next()?)
}

/// El tema `id` (sin distinguir mayúsculas); uno desconocido o vacío da el de entrada.
pub fn buscar(id: &str) -> &'static Tema {
    encontrar(id).unwrap_or(&TEMAS[0])
}

/// Un color `0xRRGGBB` como `[r, g, b]` de 0 a 1.
pub fn rgb(v: u32) -> [f32; 3] {
    let canal = |d: u32| ((v >> d) & 0xFF) as f32 / 255.0;
    [canal(16), canal(8), canal(0)]
}

/// Contraste WCAG 2.x entre dos colores `0xRRGGBB`, de 1 a 21.
pub fn contraste(a: u32, b: u32) -> f64 {
    let luminancia = |v: u32| {
        let c = |x: u32| {
            let x = f64::from(x & 0xFF) / 255.0;
            if x <= 0.03928 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * c(v >> 16) + 0.7152 * c(v >> 8) + 0.0722 * c(v)
    };
    let (x, y) = (luminancia(a), luminancia(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Extra: el borrador del editor se encuentra por su id, no sale en la lista y las imágenes
    /// de los temas que pueden cambiar llevan su huella.
    #[test]
    fn borrador_y_claves_de_imagen() {
        let vice = buscar("vice");
        assert_eq!(clave_imagen(vice), "vice");
        assert!(std::ptr::eq(de_clave_imagen("vice").unwrap(), vice));
        let borrador: &'static Tema = Box::leak(Box::new(Tema {
            id: ID_BORRADOR,
            accent: 0x00FF00,
            comunidad: None,
            ..*vice
        }));
        fijar_borrador(Some(borrador));
        assert!(std::ptr::eq(encontrar(ID_BORRADOR).unwrap(), borrador));
        assert!(todos().iter().all(|t| t.id != ID_BORRADOR));
        let clave = clave_imagen(borrador);
        assert!(clave.starts_with("_editor~"), "{clave}");
        assert!(std::ptr::eq(de_clave_imagen(&clave).unwrap(), borrador));
        assert_ne!(huella(borrador), huella(vice));
        fijar_borrador(None);
        assert!(encontrar(ID_BORRADOR).is_none());
    }

    #[test]
    fn buscar_tema() {
        assert_eq!(buscar("vice").id, "vice");
        assert_eq!(buscar(" Azulejo ").id, "azulejo");
        assert_eq!(buscar("").id, TEMAS[0].id);
        assert_eq!(buscar("no-existe").id, TEMAS[0].id);
    }

    #[test]
    fn ids_unicos() {
        for (i, t) in TEMAS.iter().enumerate() {
            assert!(TEMAS[..i].iter().all(|u| u.id != t.id), "{}", t.id);
        }
    }

    #[test]
    fn rgb_de_hex() {
        assert_eq!(rgb(0xFF0080), [1.0, 0.0, 128.0 / 255.0]);
    }

    /// WCAG 2.x en todos los temas: el texto sobre el acento (AA), el texto sobre el fondo y las
    /// tarjetas (AAA) y el texto secundario sobre el fondo (AA).
    #[test]
    fn contraste_wcag() {
        assert!((contraste(0x000000, 0xFFFFFF) - 21.0).abs() < 1e-9);
        assert!((contraste(0x777777, 0x777777) - 1.0).abs() < 1e-9);
        for t in TEMAS {
            let c = contraste(t.accent_text, t.accent);
            assert!(c >= 4.5, "{}: texto sobre el acento {c:.2}", t.id);
            for (fondo, nombre) in [(t.bg, "bg"), (t.surface, "surface")] {
                let c = contraste(t.text_primary, fondo);
                assert!(c >= 7.0, "{}: text_primary sobre {nombre} {c:.2}", t.id);
            }
            let c = contraste(t.text_secondary, t.bg);
            assert!(c >= 4.5, "{}: text_secondary sobre bg {c:.2}", t.id);
        }
    }
}
