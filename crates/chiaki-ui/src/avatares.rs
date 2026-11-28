//! Extra (rediseño): la imagen propia de un perfil («Tu imagen…» en «Nuevo perfil» y «Editar
//! perfil»).
//!
//! Se elige una PNG, JPG o WebP; se recorta el cuadrado del centro, se reduce a [`LADO`] px y se
//! guarda una copia PNG en `avatares/`, dentro de la carpeta de datos. En el perfil queda solo el
//! nombre de esa copia (nunca la ruta del original). Si la copia falta o no se puede leer, el
//! perfil se ve con su ajolote, sin errores.

use std::path::{Path, PathBuf};

use chiaki_i18n::t;
use image::{DynamicImage, ImageFormat, ImageReader, Limits, RgbaImage};

/// Lado de la copia, en px (las tarjetas más grandes la muestran a 140 px).
pub const LADO: u32 = 256;
/// La imagen elegida no puede pesar más (en bytes).
pub const MAX_BYTES: u64 = 32 * 1024 * 1024;
/// Ni medir más de esto por lado (en px).
pub const MAX_PIXELES_LADO: u32 = 8192;

/// Comienzo y final del nombre de las copias: `avatar-<números>.png`.
const PREFIJO: &str = "avatar-";
const EXTENSION: &str = ".png";

/// Por qué no se pudo usar la imagen elegida.
#[derive(Debug)]
pub enum Error {
    /// No es una PNG, JPG ni WebP.
    Tipo,
    /// Pesa o mide demasiado.
    Grande,
    /// No se pudo leer o está dañada.
    Leer(String),
    /// No se pudo guardar la copia.
    Guardar(String),
}

impl Error {
    /// Para el aviso (traducido).
    pub fn texto(&self) -> &'static str {
        match self {
            Error::Tipo => t!("perfiles.icono_error_tipo"),
            Error::Grande => t!("perfiles.icono_error_grande"),
            Error::Leer(_) => t!("perfiles.icono_error_leer"),
            Error::Guardar(_) => t!("perfiles.icono_error_guardar"),
        }
    }
}

/// Para el log (en inglés y sin rutas).
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Tipo => write!(f, "not a PNG, JPEG or WebP image"),
            Error::Grande => write!(f, "the image is too large"),
            Error::Leer(e) => write!(f, "could not read the image: {e}"),
            Error::Guardar(e) => write!(f, "could not save the copy: {e}"),
        }
    }
}

/// La carpeta de las copias, dentro de la de datos.
pub fn carpeta() -> PathBuf {
    chiaki_settings::app_paths::path_for("avatares")
}

/// ¿`nombre` es el de una copia hecha aquí? (`avatar-<números>.png`, sin carpetas: lo que
/// venga de los ajustes no puede apuntar a otro lado).
pub fn es_nombre_valido(nombre: &str) -> bool {
    nombre
        .strip_prefix(PREFIJO)
        .and_then(|r| r.strip_suffix(EXTENSION))
        .is_some_and(|n| !n.is_empty() && n.len() <= 24 && n.bytes().all(|b| b.is_ascii_digit()))
}

/// La copia `nombre` en `carpeta`, si el nombre es válido y el archivo sigue ahí.
pub fn ruta_en(carpeta: &Path, nombre: &str) -> Option<PathBuf> {
    if !es_nombre_valido(nombre) {
        return None;
    }
    let ruta = carpeta.join(nombre);
    ruta.is_file().then_some(ruta)
}

/// La copia `nombre` en la carpeta de datos (ver [`ruta_en`]).
pub fn ruta(nombre: &str) -> Option<PathBuf> {
    ruta_en(&carpeta(), nombre)
}

/// El cuadrado del centro de `img`, reducido a `lado` px como mucho (una imagen más chica no
/// se agranda).
pub fn recortar(img: &DynamicImage, lado: u32) -> RgbaImage {
    let (ancho, alto) = (img.width(), img.height());
    let cuadrado = ancho.min(alto).max(1);
    let x = (ancho.saturating_sub(cuadrado)) / 2;
    let y = (alto.saturating_sub(cuadrado)) / 2;
    let centro = img.crop_imm(x, y, cuadrado, cuadrado);
    let final_ = lado.min(cuadrado).max(1);
    if final_ == cuadrado {
        centro.to_rgba8()
    } else {
        centro
            .resize_exact(final_, final_, image::imageops::FilterType::Lanczos3)
            .to_rgba8()
    }
}

/// Lee `origen` (PNG, JPG o WebP, con límites de peso y medidas).
fn leer(origen: &Path) -> Result<DynamicImage, Error> {
    let peso = std::fs::metadata(origen)
        .map_err(|e| Error::Leer(e.kind().to_string()))?
        .len();
    if peso > MAX_BYTES {
        return Err(Error::Grande);
    }
    let mut lector = ImageReader::open(origen)
        .map_err(|e| Error::Leer(e.kind().to_string()))?
        .with_guessed_format()
        .map_err(|e| Error::Leer(e.kind().to_string()))?;
    if !matches!(
        lector.format(),
        Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP)
    ) {
        return Err(Error::Tipo);
    }
    let mut limites = Limits::default();
    limites.max_image_width = Some(MAX_PIXELES_LADO);
    limites.max_image_height = Some(MAX_PIXELES_LADO);
    limites.max_alloc = Some(512 * 1024 * 1024);
    lector.limits(limites);
    lector.decode().map_err(|e| match e {
        image::ImageError::Limits(_) => Error::Grande,
        image::ImageError::Unsupported(_) => Error::Tipo,
        e => Error::Leer(e.to_string()),
    })
}

/// Recorta y reduce `origen` y guarda la copia en `carpeta` con un nombre nuevo (gpui guarda
/// las imágenes por ruta: con el mismo nombre se vería la de antes). Devuelve ese nombre.
pub fn guardar_en(origen: &Path, carpeta: &Path) -> Result<String, Error> {
    let img = leer(origen)?;
    let copia = recortar(&img, LADO);
    std::fs::create_dir_all(carpeta).map_err(|e| Error::Guardar(e.kind().to_string()))?;
    let marca = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    // Dos en el mismo milisegundo: el siguiente número libre.
    let nombre = (0u128..1000)
        .map(|i| format!("{PREFIJO}{}{EXTENSION}", marca + i))
        .find(|n| !carpeta.join(n).exists())
        .ok_or_else(|| Error::Guardar("no free name".to_owned()))?;
    copia
        .save_with_format(carpeta.join(&nombre), ImageFormat::Png)
        .map_err(|e| Error::Guardar(e.to_string()))?;
    Ok(nombre)
}

/// Lo mismo, en la carpeta de datos.
pub fn guardar(origen: &Path) -> Result<String, Error> {
    guardar_en(origen, &carpeta())
}

/// Borra de `carpeta` las copias que ya no usa ningún perfil (las de un formulario cancelado,
/// las cambiadas por otra y las de perfiles borrados). Solo toca archivos `avatar-<n>.png`.
pub fn limpiar_en(carpeta: &Path, en_uso: &[&str]) {
    let Ok(dir) = std::fs::read_dir(carpeta) else {
        return;
    };
    for entrada in dir.flatten() {
        let nombre = entrada.file_name().to_string_lossy().into_owned();
        if es_nombre_valido(&nombre) && !en_uso.contains(&nombre.as_str()) {
            if let Err(e) = std::fs::remove_file(entrada.path()) {
                tracing::warn!(
                    "profile icons: could not delete an unused copy: {}",
                    e.kind()
                );
            }
        }
    }
}

/// Lo mismo, en la carpeta de datos.
pub fn limpiar(en_uso: &[&str]) {
    limpiar_en(&carpeta(), en_uso);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Una carpeta temporal propia de cada prueba (se borra al terminar).
    struct Temporal(PathBuf);

    impl Temporal {
        fn nueva(nombre: &str) -> Self {
            let p = std::env::temp_dir()
                .join(format!("axolot-avatares-{nombre}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).expect("carpeta temporal");
            Temporal(p)
        }
    }

    impl Drop for Temporal {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Una imagen de `ancho × alto` con el centro rojo y los bordes azules.
    fn imagen(ancho: u32, alto: u32) -> DynamicImage {
        let lado = ancho.min(alto);
        let (x0, y0) = ((ancho - lado) / 2, (alto - lado) / 2);
        DynamicImage::ImageRgba8(RgbaImage::from_fn(ancho, alto, |x, y| {
            let dentro = x >= x0 && x < x0 + lado && y >= y0 && y < y0 + lado;
            if dentro {
                image::Rgba([255, 0, 0, 255])
            } else {
                image::Rgba([0, 0, 255, 255])
            }
        }))
    }

    #[test]
    fn recorta_el_cuadrado_del_centro_y_lo_reduce() {
        // Apaisada: se queda con el cuadrado del medio (rojo), sin nada de los costados.
        let r = recortar(&imagen(900, 300), LADO);
        assert_eq!(r.dimensions(), (LADO, LADO));
        assert!(r.pixels().all(|p| p.0 == [255, 0, 0, 255]));
        // Vertical, igual.
        let r = recortar(&imagen(300, 1200), LADO);
        assert_eq!(r.dimensions(), (LADO, LADO));
        assert!(r.pixels().all(|p| p.0 == [255, 0, 0, 255]));
        // Una chica no se agranda.
        let r = recortar(&imagen(80, 120), LADO);
        assert_eq!(r.dimensions(), (80, 80));
        assert!(r.pixels().all(|p| p.0 == [255, 0, 0, 255]));
    }

    #[test]
    fn solo_nombres_de_copias() {
        assert!(es_nombre_valido("avatar-1795808891730.png"));
        for malo in [
            "",
            "avatar-.png",
            "avatar-12a.png",
            "avatar-12.jpg",
            "../avatar-12.png",
            "avatar-12.png/x",
            "C:\\avatar-12.png",
            "fondo-12.png",
        ] {
            assert!(!es_nombre_valido(malo), "{malo}");
        }
    }

    #[test]
    fn guarda_una_copia_reducida_y_la_encuentra() {
        let t = Temporal::nueva("guardar");
        let origen = t.0.join("foto de origen.jpg");
        imagen(1000, 600)
            .to_rgb8()
            .save_with_format(&origen, ImageFormat::Jpeg)
            .unwrap();
        let destino = t.0.join("avatares");
        let nombre = guardar_en(&origen, &destino).expect("se guarda");
        assert!(es_nombre_valido(&nombre), "{nombre}");
        let ruta = ruta_en(&destino, &nombre).expect("la copia está");
        let copia = image::open(&ruta).unwrap();
        assert_eq!((copia.width(), copia.height()), (LADO, LADO));
        // El original no se toca y la copia no lo nombra.
        assert!(origen.is_file());
        assert!(!nombre.contains("foto"));
        // Otra copia: otro nombre (gpui guarda las imágenes por ruta).
        let otra = guardar_en(&origen, &destino).unwrap();
        assert_ne!(otra, nombre);
        // WebP y PNG también.
        let webp = t.0.join("a.webp");
        imagen(64, 64)
            .save_with_format(&webp, ImageFormat::WebP)
            .unwrap();
        assert!(guardar_en(&webp, &destino).is_ok());
        let png = t.0.join("a.png");
        imagen(64, 64)
            .save_with_format(&png, ImageFormat::Png)
            .unwrap();
        assert!(guardar_en(&png, &destino).is_ok());
    }

    #[test]
    fn lo_que_no_es_imagen_no_se_guarda() {
        let t = Temporal::nueva("malas");
        let destino = t.0.join("avatares");
        // Un texto: no es imagen. Con nombre de PNG, se intenta y no se puede leer.
        let texto = t.0.join("no-soy.txt");
        std::fs::write(&texto, "hola").unwrap();
        assert!(matches!(guardar_en(&texto, &destino), Err(Error::Tipo)));
        let falsa = t.0.join("no-soy.png");
        std::fs::write(&falsa, "hola").unwrap();
        assert!(matches!(guardar_en(&falsa, &destino), Err(Error::Leer(_))));
        let gif = t.0.join("a.gif");
        std::fs::write(&gif, b"GIF89a\x01\x00\x01\x00\x00\x00\x00;").unwrap();
        assert!(matches!(guardar_en(&gif, &destino), Err(Error::Tipo)));
        let falta = t.0.join("no-existe.png");
        assert!(matches!(guardar_en(&falta, &destino), Err(Error::Leer(_))));
        // Nada quedó en la carpeta.
        assert!(std::fs::read_dir(&destino).map_or(true, |mut d| d.next().is_none()));
        // Y el texto para el aviso existe en los idiomas.
        for e in [
            Error::Tipo,
            Error::Grande,
            Error::Leer(String::new()),
            Error::Guardar(String::new()),
        ] {
            assert!(!e.texto().starts_with("perfiles."), "{e}");
        }
    }

    #[test]
    fn sin_la_copia_no_hay_ruta() {
        let t = Temporal::nueva("falta");
        // Borrada o nunca hecha: `None` (el perfil vuelve a su ajolote).
        assert_eq!(ruta_en(&t.0, "avatar-123.png"), None);
        // Un nombre raro tampoco, aunque el archivo exista.
        std::fs::write(t.0.join("otra.png"), "x").unwrap();
        assert_eq!(ruta_en(&t.0, "otra.png"), None);
        assert_eq!(ruta_en(&t.0, "../otra.png"), None);
    }

    #[test]
    fn limpiar_borra_solo_las_copias_sin_uso() {
        let t = Temporal::nueva("limpiar");
        for n in ["avatar-1.png", "avatar-2.png", "avatar-3.png", "otra.png"] {
            std::fs::write(t.0.join(n), "x").unwrap();
        }
        limpiar_en(&t.0, &["avatar-2.png"]);
        let mut quedan: Vec<String> = std::fs::read_dir(&t.0)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        quedan.sort();
        assert_eq!(quedan, ["avatar-2.png", "otra.png"]);
        // Sin carpeta, nada que hacer (y sin pánico).
        limpiar_en(&t.0.join("no-existe"), &[]);
    }
}
