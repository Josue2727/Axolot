//! Fondo de la pantalla de inicio (Ajustes → Extras → Apariencia → Fondo de inicio).
//!
//! Como los temas: la elección vive en un atómico y se lee al dibujar, así que cambia al
//! instante. Las imágenes van incrustadas en el exe (ver [`crate::icons::IMAGES`]), salvo la de
//! un tema de la comunidad, que se lee de su carpeta (ver [`imagen`]), y la de «Tu imagen…», una
//! copia en la carpeta de datos que cumple los mismos límites que la de un tema de la comunidad.

use std::path::{Path, PathBuf};
use std::sync::{PoisonError, RwLock};

use chiaki_i18n::t;
use chiaki_settings::temas::{comunidad, Tema};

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
    /// Extra (extensiones): de qué extensión viene. Entonces `nombre` es el nombre tal cual
    /// (ver [`Fondo::nombre_visible`]) y la imagen está en el disco.
    pub de_extension: Option<DeExtension>,
}

/// Extra (extensiones): un fondo que trae una extensión activa.
pub struct DeExtension {
    /// El id de la extensión.
    pub extension: &'static str,
    /// El id del fondo dentro de la extensión (para su traducción).
    pub id_local: &'static str,
    /// La imagen, ya comprobada.
    pub archivo: &'static Path,
}

impl Fondo {
    /// El nombre para mostrar: traducido en los incluidos; en los de una extensión, en el
    /// idioma de la app si la extensión lo traduce.
    pub fn nombre_visible(&self) -> gpui::SharedString {
        match &self.de_extension {
            None => chiaki_i18n::t(self.nombre).into(),
            Some(d) => {
                let cargadas = chiaki_extensiones::cargadas();
                let idioma = chiaki_i18n::actual().id;
                cargadas
                    .buscar(d.extension)
                    .and_then(|e| e.textos.fondo(d.id_local, idioma))
                    .unwrap_or(self.nombre)
                    .to_owned()
                    .into()
            }
        }
    }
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
        de_extension: None,
    },
    Fondo {
        id: "swoosh",
        nombre: "settings.extras.background_swoosh",
        ruta: Some(image_paths::BG_SWOOSH),
        opacidad: 0.7,
        de_extension: None,
    },
    Fondo {
        id: "atardecer",
        nombre: "settings.extras.background_atardecer",
        ruta: Some(image_paths::FONDO_ATARDECER),
        opacidad: 0.6,
        de_extension: None,
    },
    Fondo {
        id: "xochimilco",
        nombre: "settings.extras.background_xochimilco",
        ruta: Some(image_paths::FONDO_XOCHIMILCO),
        opacidad: 0.6,
        de_extension: None,
    },
    Fondo {
        id: "neon",
        nombre: "settings.extras.background_neon",
        ruta: Some(image_paths::FONDO_NEON),
        opacidad: 0.6,
        de_extension: None,
    },
    Fondo {
        id: "olas",
        nombre: "settings.extras.background_olas",
        ruta: Some(image_paths::FONDO_OLAS),
        opacidad: 0.6,
        de_extension: None,
    },
    Fondo {
        id: "pantano",
        nombre: "settings.extras.background_pantano",
        ruta: Some(image_paths::FONDO_PANTANO),
        opacidad: 0.6,
        de_extension: None,
    },
    Fondo {
        id: "baldosa",
        nombre: "settings.extras.background_baldosa",
        ruta: Some(image_paths::FONDO_BALDOSA),
        opacidad: 0.6,
        de_extension: None,
    },
    Fondo {
        id: PROPIO,
        nombre: "personalizar.fondo_propio",
        ruta: None,
        opacidad: 0.6,
        de_extension: None,
    },
    Fondo {
        id: "ninguno",
        nombre: "settings.extras.background_none",
        ruta: None,
        opacidad: 0.0,
        de_extension: None,
    },
];

/// Extra (extensiones): los fondos de las extensiones activas (cada lista se fija una vez y se
/// cambia entera al volver a leerlas, así que lo prestado de una vieja sigue valiendo).
static DE_EXTENSIONES: RwLock<&'static [&'static Fondo]> = RwLock::new(&[]);

/// El fondo elegido (`None` = el de entrada) y el id que se pidió (para volver a buscarlo
/// cuando cambian las extensiones).
static ACTUAL: RwLock<Option<&'static Fondo>> = RwLock::new(None);
static PEDIDO: RwLock<String> = RwLock::new(String::new());

/// Todos los fondos elegibles, en orden: los incluidos, los de las extensiones activas y al
/// final «Tu imagen…» y «Ninguno».
pub fn todos() -> Vec<&'static Fondo> {
    let (incluidos, finales): (Vec<&'static Fondo>, Vec<&'static Fondo>) = FONDOS
        .iter()
        .partition(|f| f.id != PROPIO && f.id != "ninguno");
    let de_ext = *DE_EXTENSIONES.read().unwrap_or_else(PoisonError::into_inner);
    incluidos
        .into_iter()
        .chain(de_ext.iter().copied())
        .chain(finales)
        .collect()
}

/// El fondo elegido.
pub fn actual() -> &'static Fondo {
    ACTUAL
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .unwrap_or(&FONDOS[0])
}

/// Elige el fondo `id`; uno desconocido o vacío vuelve al de entrada (si después aparece, por
/// ejemplo al activar su extensión, se usa).
pub fn usar(id: &str) {
    *PEDIDO.write().unwrap_or_else(PoisonError::into_inner) = id.to_owned();
    let f = todos().into_iter().find(|f| f.id == id);
    *ACTUAL.write().unwrap_or_else(PoisonError::into_inner) = f;
}

/// Extra (extensiones): toma los fondos de las extensiones activas (después de
/// `chiaki_extensiones::cargar`) y vuelve a buscar el elegido.
pub fn cargar_de_extensiones() {
    let cargadas = chiaki_extensiones::cargadas();
    let lista: Vec<&'static Fondo> = cargadas
        .fondos()
        .map(|(_, f)| -> &'static Fondo {
            Box::leak(Box::new(Fondo {
                id: Box::leak(f.id.clone().into_boxed_str()),
                nombre: Box::leak(f.nombre.clone().into_boxed_str()),
                ruta: None,
                opacidad: f.opacidad,
                de_extension: Some(DeExtension {
                    extension: Box::leak(f.extension.clone().into_boxed_str()),
                    id_local: Box::leak(f.id_local.clone().into_boxed_str()),
                    archivo: Box::leak(f.ruta.clone().into_boxed_path()),
                }),
            }))
        })
        .collect();
    *DE_EXTENSIONES.write().unwrap_or_else(PoisonError::into_inner) = Box::leak(lista.into_boxed_slice());
    let pedido = PEDIDO.read().unwrap_or_else(PoisonError::into_inner).clone();
    usar(&pedido);
}

/// «Tu imagen…»: una imagen de la PC, copiada a la carpeta de datos (ver [`copiar_propia`]).
pub const PROPIO: &str = "propio";

/// La imagen propia en uso (ya comprobada), si hay.
static PROPIA: RwLock<Option<PathBuf>> = RwLock::new(None);

/// La carpeta de las imágenes propias, dentro de la de datos.
fn carpeta_propia() -> PathBuf {
    chiaki_settings::app_paths::path_for("fondos")
}

/// Fija la imagen propia por su nombre de archivo (`plus/fondo_propio`), si sigue ahí y
/// cumple los límites de los temas de la comunidad. Vacío o mal = sin imagen propia.
pub fn usar_propia(nombre: &str) {
    let nombre = nombre.trim();
    let ruta = if nombre.is_empty() {
        None
    } else {
        match comunidad::comprobar_fondo(&carpeta_propia(), nombre) {
            Ok(r) => Some(r),
            Err(e) => {
                tracing::warn!("home background: the custom image can't be used ({e})");
                None
            }
        }
    };
    *PROPIA.write().unwrap_or_else(PoisonError::into_inner) = ruta;
}

/// La imagen propia en uso.
pub fn propia() -> Option<PathBuf> {
    PROPIA
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// Lo del perfil que se lee al arrancar y al cambiar de perfil.
pub fn desde_ajustes(s: &chiaki_settings::Settings) {
    usar(&s.plus_fondo());
    usar_propia(&s.plus_fondo_propio());
}

/// La muestra del fondo `f` con el tema en uso (para Ajustes › Apariencia).
pub fn vista(f: &Fondo) -> Option<(gpui::ImageSource, f32)> {
    imagen_con(f, chiaki_settings::temas::buscar(crate::theme::actual().id))
}

/// Por qué no se pudo usar una imagen propia.
#[derive(Debug)]
pub enum ErrorPropia {
    Problema(comunidad::Fondo),
    Archivo(String),
}

impl ErrorPropia {
    /// Para el aviso (traducido).
    pub fn texto(&self) -> &'static str {
        match self {
            ErrorPropia::Problema(comunidad::Fondo::Tipo) => t!("personalizar.error_tipo"),
            ErrorPropia::Problema(comunidad::Fondo::Grande) => t!("personalizar.error_grande"),
            ErrorPropia::Problema(comunidad::Fondo::Medidas) => t!("personalizar.error_medidas"),
            _ => t!("personalizar.error_leer"),
        }
    }
}

impl std::fmt::Display for ErrorPropia {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ErrorPropia::Problema(p) => write!(f, "{p}"),
            ErrorPropia::Archivo(e) => write!(f, "{e}"),
        }
    }
}

/// El comienzo del nombre de las imágenes de un perfil (`principal-`, `Ana-`…).
fn prefijo(perfil: &str) -> String {
    let limpio: String = perfil
        .trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if limpio.is_empty() {
        "principal-".to_owned()
    } else {
        format!("{limpio}-")
    }
}

/// ¿`nombre` es una imagen propia de este perfil? (`<prefijo><números>.<png|jpg>`; así no se
/// confunde «a-» con las de «a-b-»).
fn es_de(nombre: &str, prefijo: &str) -> bool {
    let Some(resto) = nombre.strip_prefix(prefijo) else {
        return false;
    };
    match resto.split_once('.') {
        Some((numero, ext)) => {
            !numero.is_empty()
                && numero.chars().all(|c| c.is_ascii_digit())
                && matches!(ext, "png" | "jpg")
        }
        None => false,
    }
}

/// Comprueba `origen` con los límites de los temas de la comunidad y lo copia a la carpeta de
/// datos con un nombre nuevo (gpui guarda las imágenes por ruta: con el mismo nombre se vería la
/// de antes). Borra las anteriores de este perfil. Devuelve el nombre del archivo nuevo.
pub fn copiar_propia(origen: &Path, perfil: &str) -> Result<String, ErrorPropia> {
    let carpeta = origen
        .parent()
        .ok_or(ErrorPropia::Problema(comunidad::Fondo::NoExiste))?;
    let nombre = origen
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(ErrorPropia::Problema(comunidad::Fondo::NoExiste))?;
    let ruta = comunidad::comprobar_fondo(carpeta, nombre).map_err(ErrorPropia::Problema)?;
    let ext = match ruta
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("png") => "png",
        _ => "jpg",
    };
    let destino = carpeta_propia();
    std::fs::create_dir_all(&destino).map_err(|e| ErrorPropia::Archivo(e.to_string()))?;
    let prefijo = prefijo(perfil);
    let marca = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let nuevo = format!("{prefijo}{marca}.{ext}");
    std::fs::copy(&ruta, destino.join(&nuevo)).map_err(|e| ErrorPropia::Archivo(e.to_string()))?;
    if let Ok(dir) = std::fs::read_dir(&destino) {
        for e in dir.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n != nuevo && es_de(&n, &prefijo) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    Ok(nuevo)
}

/// La imagen de Inicio y su opacidad, o `None` sin fondo.
pub fn imagen() -> Option<(gpui::ImageSource, f32)> {
    let tema = chiaki_settings::temas::buscar(crate::theme::actual().id);
    // Con «Tu imagen…» elegido pero sin imagen (se borró o no cumple los límites), el de
    // entrada.
    imagen_con(actual(), tema).or_else(|| {
        (actual().id == PROPIO)
            .then(|| imagen_con(&FONDOS[0], tema))
            .flatten()
    })
}

/// La imagen del fondo `f` con el tema `tema`.
fn imagen_con(f: &Fondo, tema: &Tema) -> Option<(gpui::ImageSource, f32)> {
    if f.id == PROPIO {
        return propia().map(|r| (r.into(), f.opacidad));
    }
    if let Some(d) = &f.de_extension {
        return Some((d.archivo.into(), f.opacidad));
    }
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

    /// Extra (extensiones): la lista completa lleva los incluidos, después los de las extensiones
    /// y al final «Tu imagen…» y «Ninguno».
    #[test]
    fn todos_termina_con_propio_y_ninguno() {
        let todos = todos();
        assert!(todos.len() >= FONDOS.len());
        let n = todos.len();
        assert_eq!((todos[n - 2].id, todos[n - 1].id), (PROPIO, "ninguno"));
        assert_eq!(todos[0].id, SEGUN_TEMA);
        for f in FONDOS {
            assert!(todos.iter().any(|g| g.id == f.id), "{}", f.id);
            assert_eq!(f.nombre_visible().to_string(), chiaki_i18n::t(f.nombre));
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
        // «Tu imagen…» sin imagen (nunca se eligió, se borró o no cumple los límites): el de
        // entrada, que con los temas integrados es el swoosh.
        usar(PROPIO);
        assert_eq!(actual().id, PROPIO);
        assert_eq!(
            incrustada(imagen()).as_deref(),
            Some(image_paths::BG_SWOOSH)
        );
        usar("swoosh");
        assert_eq!(actual().id, "swoosh");
    }

    /// Con «Según el tema», la imagen de un tema de la comunidad (la carga y sus comprobaciones
    /// se prueban en `chiaki_settings::temas::comunidad`).
    #[test]
    fn fondo_de_un_tema_de_la_comunidad() {
        use chiaki_settings::temas::{buscar, Comunidad};
        let ruta = std::env::temp_dir().join("axolot-temas").join("cielo.png");
        let fijo = |r: std::path::PathBuf| &*Box::leak(r.into_boxed_path());
        let tema: &'static Tema = Box::leak(Box::new(Tema {
            id: "prueba_fondo",
            nombre: "Prueba",
            comunidad: Some(Comunidad {
                autor: "",
                archivo: fijo(ruta.with_file_name("prueba.toml")),
                fondo: Some(fijo(ruta.clone())),
                extension: None,
            }),
            ..*buscar("vice")
        }));
        match imagen_con(&FONDOS[0], tema) {
            Some((gpui::ImageSource::Resource(gpui::Resource::Path(p)), o)) => {
                assert_eq!(&*p, ruta.as_path());
                assert!((o - 0.6).abs() < 1e-6);
            }
            _ => panic!("debía ser la imagen del tema"),
        }
        // Con otro fondo elegido, el del tema no cuenta.
        assert!(imagen_con(FONDOS.iter().find(|f| f.id == "ninguno").unwrap(), tema).is_none());
        // Sin imagen propia, el swoosh.
        assert_eq!(
            imagen_con(&FONDOS[0], buscar("vice")).map(|(_, o)| o),
            Some(0.7)
        );
    }

    #[test]
    fn las_propias_de_cada_perfil() {
        assert_eq!(prefijo(""), "principal-");
        assert_eq!(prefijo("Ana María"), "Ana_Mar_a-");
        assert!(es_de("a-123.png", "a-"));
        assert!(es_de("a-123.jpg", "a-"));
        assert!(!es_de("a-b-123.png", "a-"));
        assert!(!es_de("a-.png", "a-"));
        assert!(!es_de("a-123.gif", "a-"));
    }

    /// La copia se comprueba con los límites de los temas de la comunidad; con «Tu imagen…»
    /// elegido y sin imagen, Inicio usa el de entrada.
    #[test]
    fn copiar_una_propia_comprueba_los_limites() {
        let carpeta = std::env::temp_dir().join(format!("axolot-fondo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&carpeta);
        std::fs::create_dir_all(&carpeta).unwrap();
        // Un texto con nombre de PNG no es una imagen.
        let falsa = carpeta.join("falsa.png");
        std::fs::write(&falsa, "hola").unwrap();
        assert!(matches!(
            copiar_propia(&falsa, "Leo"),
            Err(ErrorPropia::Problema(comunidad::Fondo::Tipo))
        ));
        // Uno que no existe.
        assert!(copiar_propia(&carpeta.join("no-existe.png"), "Leo").is_err());
        // Sin imagen propia en uso, `PROPIO` no tiene imagen propia.
        usar_propia("");
        assert!(propia().is_none());
        let propio = FONDOS.iter().find(|f| f.id == PROPIO).unwrap();
        assert!(imagen_con(propio, chiaki_settings::temas::buscar("vice")).is_none());
        // Y los textos de los avisos existen.
        for e in [
            ErrorPropia::Problema(comunidad::Fondo::Tipo),
            ErrorPropia::Problema(comunidad::Fondo::Grande),
            ErrorPropia::Problema(comunidad::Fondo::Medidas),
            ErrorPropia::Archivo(String::new()),
        ] {
            assert!(!e.texto().starts_with("personalizar."), "{e}");
        }
        let _ = std::fs::remove_dir_all(&carpeta);
    }
}
