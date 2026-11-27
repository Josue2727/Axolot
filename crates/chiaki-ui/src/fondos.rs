//! Fondo de la pantalla de inicio (Ajustes → Extras → Apariencia → Fondo de inicio).
//!
//! Como los temas: la elección vive en un atómico y se lee al dibujar, así que cambia al
//! instante. Las imágenes van incrustadas en el exe (ver [`crate::icons::IMAGES`]), salvo la de
//! un tema de la comunidad, que se lee de su carpeta (ver [`imagen`]).

use std::sync::atomic::{AtomicUsize, Ordering};

use chiaki_settings::temas::Tema;

use crate::icons::image_paths;

/// Un fondo elegible.
pub struct Fondo {
    /// Valor guardado en `plus/fondo`.
    pub id: &'static str,
    /// Clave de traducción del nombre.
    pub nombre: &'static str,
    /// Imagen incrustada, o `None` para «sin fondo» y para [`SEGUN_TEMA`].
    pub ruta: Option<&'static str>,
    /// Opacidad sobre el color de fondo del tema: las escenas van más tenues que el
    /// swoosh (ya desenfocado) para que el texto de Inicio se siga leyendo.
    pub opacidad: f32,
}

/// «Según el tema»: la imagen del tema si trae una (los de la comunidad pueden), y si no, el
/// swoosh de siempre. Es el de entrada, así que con los temas integrados nada cambia.
pub const SEGUN_TEMA: &str = "tema";

/// Todos los fondos; el primero es el de entrada.
pub static FONDOS: &[Fondo] = &[
    Fondo {
        id: SEGUN_TEMA,
        nombre: "settings.extras.background_theme",
        ruta: None,
        opacidad: 0.6,
    },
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

/// La imagen de Inicio y su opacidad, o `None` sin fondo.
pub fn imagen() -> Option<(gpui::ImageSource, f32)> {
    imagen_con(
        actual(),
        chiaki_settings::temas::buscar(crate::theme::actual().id),
    )
}

/// La imagen del fondo `f` con el tema `tema`.
fn imagen_con(f: &Fondo, tema: &Tema) -> Option<(gpui::ImageSource, f32)> {
    if f.id != SEGUN_TEMA {
        return Some((f.ruta?.into(), f.opacidad));
    }
    if let Some(ruta) = tema.comunidad.as_ref().and_then(|c| c.fondo) {
        return Some((ruta.into(), f.opacidad));
    }
    let swoosh = FONDOS.iter().find(|f| f.id == "swoosh")?;
    Some((swoosh.ruta?.into(), swoosh.opacidad))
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
        let incrustada = |i: Option<(gpui::ImageSource, f32)>| match i {
            Some((gpui::ImageSource::Resource(gpui::Resource::Embedded(r)), _)) => {
                Some(r.to_string())
            }
            _ => None,
        };
        usar("neon");
        assert_eq!(actual().id, "neon");
        assert_eq!(
            incrustada(imagen()).as_deref(),
            Some(image_paths::FONDO_NEON)
        );
        usar("ninguno");
        assert!(actual().ruta.is_none());
        assert!(imagen().is_none());
        usar("no-existe");
        assert_eq!(actual().id, SEGUN_TEMA);
        usar("");
        assert_eq!(actual().id, SEGUN_TEMA);
        // Los temas integrados no traen imagen: queda el swoosh de siempre.
        assert_eq!(
            incrustada(imagen()).as_deref(),
            Some(image_paths::BG_SWOOSH)
        );
        usar("swoosh");
        assert_eq!(actual().id, "swoosh");
    }

    /// La imagen de un tema de la comunidad se lee de su carpeta.
    #[test]
    fn fondo_de_un_tema_de_la_comunidad() {
        use chiaki_settings::temas::comunidad;
        let c = std::env::temp_dir().join(format!("axolot-fondo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&c);
        std::fs::create_dir_all(&c).unwrap();
        let vice = chiaki_settings::temas::buscar("vice");
        let toml = comunidad::a_toml(vice, "prueba_fondo", "Prueba", "", Some("cielo.png"));
        std::fs::write(c.join("prueba.toml"), toml).unwrap();
        // Solo se mira la cabecera.
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        png.extend(640u32.to_be_bytes());
        png.extend(360u32.to_be_bytes());
        std::fs::write(c.join("cielo.png"), png).unwrap();
        let informe = comunidad::cargar_de(&c);
        assert_eq!((informe.cargados, informe.avisos.len()), (1, 0));
        let tema = chiaki_settings::temas::buscar("prueba_fondo");
        let ruta = c.join("cielo.png");
        assert_eq!(
            tema.comunidad.as_ref().and_then(|t| t.fondo),
            Some(ruta.as_path())
        );
        match imagen_con(&FONDOS[0], tema) {
            Some((gpui::ImageSource::Resource(gpui::Resource::Path(p)), o)) => {
                assert_eq!(&*p, ruta.as_path());
                assert!((o - 0.6).abs() < 1e-6);
            }
            _ => panic!("debía ser la imagen del tema"),
        }
        // Con otro fondo elegido, el del tema no cuenta.
        assert!(imagen_con(FONDOS.iter().find(|f| f.id == "ninguno").unwrap(), tema).is_none());
        let _ = std::fs::remove_dir_all(&c);
    }
}
