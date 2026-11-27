//! Fondo de la pantalla de inicio (Ajustes → Extras → Apariencia → Fondo de inicio).
//!
//! Como los temas: la elección vive en un atómico y se lee al dibujar, así que cambia al
//! instante. Las imágenes van incrustadas en el exe (ver [`crate::icons::IMAGES`]).

use std::sync::atomic::{AtomicUsize, Ordering};

use crate::icons::image_paths;

/// Un fondo elegible.
pub struct Fondo {
    /// Valor guardado en `plus/fondo`.
    pub id: &'static str,
    /// Clave de traducción del nombre.
    pub nombre: &'static str,
    /// Imagen incrustada, o `None` para «sin fondo».
    pub ruta: Option<&'static str>,
    /// Opacidad sobre el color de fondo del tema: las escenas van más tenues que el
    /// swoosh (ya desenfocado) para que el texto de Inicio se siga leyendo.
    pub opacidad: f32,
}

/// Todos los fondos; el primero es el de entrada.
pub static FONDOS: &[Fondo] = &[
    Fondo {
        id: "swoosh",
        nombre: "settings.extras.background_swoosh",
        ruta: Some(image_paths::BG_SWOOSH),
        opacidad: 0.7,
    },
    Fondo {
        id: "atardecer",
        nombre: "settings.extras.background_atardecer",
        ruta: Some(image_paths::FONDO_ATARDECER),
        opacidad: 0.6,
    },
    Fondo {
        id: "xochimilco",
        nombre: "settings.extras.background_xochimilco",
        ruta: Some(image_paths::FONDO_XOCHIMILCO),
        opacidad: 0.6,
    },
    Fondo {
        id: "neon",
        nombre: "settings.extras.background_neon",
        ruta: Some(image_paths::FONDO_NEON),
        opacidad: 0.6,
    },
    Fondo {
        id: "olas",
        nombre: "settings.extras.background_olas",
        ruta: Some(image_paths::FONDO_OLAS),
        opacidad: 0.6,
    },
    Fondo {
        id: "pantano",
        nombre: "settings.extras.background_pantano",
        ruta: Some(image_paths::FONDO_PANTANO),
        opacidad: 0.6,
    },
    Fondo {
        id: "baldosa",
        nombre: "settings.extras.background_baldosa",
        ruta: Some(image_paths::FONDO_BALDOSA),
        opacidad: 0.6,
    },
    Fondo {
        id: "ninguno",
        nombre: "settings.extras.background_none",
        ruta: None,
        opacidad: 0.0,
    },
];

static ACTUAL: AtomicUsize = AtomicUsize::new(0);

/// El fondo elegido.
pub fn actual() -> &'static Fondo {
    &FONDOS[ACTUAL.load(Ordering::Relaxed).min(FONDOS.len() - 1)]
}

/// Elige el fondo `id`; uno desconocido o vacío vuelve al de entrada.
pub fn usar(id: &str) {
    let i = FONDOS.iter().position(|f| f.id == id).unwrap_or(0);
    ACTUAL.store(i, Ordering::Relaxed);
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn ids_unicos_e_imagenes_incrustadas() {
        for (i, f) in FONDOS.iter().enumerate() {
            assert!(
                FONDOS[..i].iter().all(|g| g.id != f.id),
                "id repetido: {}",
                f.id
            );
            if let Some(ruta) = f.ruta {
                let img = crate::icons::IMAGES
                    .iter()
                    .find(|(p, _)| *p == ruta)
                    .unwrap_or_else(|| panic!("{ruta} no está en IMAGES"));
                assert!(img.1.starts_with(b"\x89PNG"), "{ruta} no es PNG");
            }
            assert_ne!(
                chiaki_i18n::t(f.nombre),
                f.nombre,
                "falta {} en locales/en",
                f.nombre
            );
        }
    }

    #[test]
    fn elegir_fondo() {
        usar("neon");
        assert_eq!(actual().id, "neon");
        usar("ninguno");
        assert!(actual().ruta.is_none());
        usar("no-existe");
        assert_eq!(actual().id, "swoosh");
        usar("");
        assert_eq!(actual().id, "swoosh");
    }
}
