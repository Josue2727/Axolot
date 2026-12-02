//! Extra: search Openverse for a Home background (Settings › Appearance › Home background).
//!
//! Openverse (openverse.org, run by WordPress) indexes openly licensed pictures. Only the ones
//! marked CC0 or with the Public Domain Mark are asked for, wide and large, and results flagged
//! as mature or sensitive are dropped. Nothing is sent until the user searches; then the words go
//! to api.openverse.org, without an account. The thumbnails and the chosen picture come from
//! where Openverse points: Wikimedia Commons directly (Openverse's proxy fails for many of its
//! pictures), the rest through Openverse. The chosen picture is cropped to 1920×1080 and saved as
//! «Your image» (see [`crate::fondos::copiar_propia`]), with its credit.
//!
//! Openverse doesn't check every license by hand, so Settings says so and keeps the source.

use std::collections::HashMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use image::imageops::FilterType;

use crate::fondos::Credito;
use crate::galeria::Licencia;

const API: &str = "https://api.openverse.org/v1/images/";

/// Results per page.
pub const POR_PAGINA: u32 = 20;

/// The most that is read for an answer, a thumbnail and a picture.
const MAX_RESPUESTA: u64 = 4 * 1024 * 1024;
const MAX_MINIATURA: u64 = 4 * 1024 * 1024;
const MAX_IMAGEN: u64 = 40 * 1024 * 1024;

/// What Home's background is cropped to.
const ANCHO: u32 = 1920;
const ALTO: u32 = 1080;

/// Thumbnails older than this are deleted when a new search starts.
const VIDA_MINIATURA: Duration = Duration::from_secs(24 * 60 * 60);

/// A picture found on Openverse.
#[derive(Clone, Debug, PartialEq)]
pub struct Resultado {
    /// Openverse's id (a UUID): also the thumbnail's file name.
    pub id: String,
    pub titulo: String,
    pub autor: String,
    /// Where it's from (Wikimedia Commons, StockSnap…).
    pub sitio: String,
    pub licencia: Licencia,
    /// The page of the original (https).
    pub fuente: String,
    /// The picture itself and its thumbnail (https).
    pub url: String,
    pub miniatura: String,
    pub ancho: u32,
    pub alto: u32,
}

impl Resultado {
    /// The credit kept with «Your image»: the author, or else the site it's from.
    pub fn credito(&self) -> Credito {
        let autor = [&self.autor, &self.sitio, &self.titulo]
            .into_iter()
            .find(|a| !a.is_empty())
            .cloned()
            .unwrap_or_default();
        Credito {
            autor,
            licencia: self.licencia,
            fuente: self.fuente.clone(),
        }
    }
}

/// A page of results and how many pages there are.
pub struct Pagina {
    pub resultados: Vec<Resultado>,
    pub paginas: u32,
}

/// Where a search stands, for Settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Estado {
    #[default]
    Nada,
    Buscando,
    Listo,
    Fallo,
}

/// The search on screen (kept in Settings' state while the app runs).
#[derive(Default)]
pub struct Busqueda {
    /// The words that were searched (the field may have changed since).
    pub texto: String,
    pub estado: Estado,
    pub resultados: Vec<Resultado>,
    /// Each result's thumbnail once it's here (`None`: it couldn't be had).
    pub miniaturas: HashMap<String, Option<PathBuf>>,
    pub pagina: u32,
    pub paginas: u32,
    /// The result being downloaded to become the background.
    pub eligiendo: Option<String>,
    /// Goes up with each search, so a late answer to an older one is dropped.
    pub vez: u64,
}

impl Busqueda {
    /// Is there another page?
    pub fn hay_mas(&self) -> bool {
        self.estado == Estado::Listo && self.pagina < self.paginas
    }

    /// Adds a page, without repeating results.
    pub fn sumar(&mut self, pagina: u32, p: Pagina) {
        self.pagina = pagina;
        self.paginas = p.paginas;
        self.estado = Estado::Listo;
        for r in p.resultados {
            if !self.resultados.iter().any(|v| v.id == r.id) {
                self.resultados.push(r);
            }
        }
    }
}

fn agente(segundos: u64) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout(Duration::from_secs(segundos))
        .https_only(true)
        // Wikimedia asks for a User-Agent that says who's calling.
        .user_agent(concat!(
            "Axolot/",
            env!("CARGO_PKG_VERSION"),
            " (+https://github.com/Josue2727/Axolot)"
        ))
        .build()
}

/// The error without the URL (it carries what the user searched).
fn error(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(codigo, _) => format!("status {codigo}"),
        ureq::Error::Transport(t) => t.kind().to_string(),
    }
}

fn leer(resp: ureq::Response, maximo: u64) -> Result<Vec<u8>, String> {
    let mut datos = Vec::new();
    resp.into_reader()
        .take(maximo + 1)
        .read_to_end(&mut datos)
        .map_err(|e| e.kind().to_string())?;
    if datos.len() as u64 > maximo {
        return Err(format!("more than {maximo} bytes"));
    }
    Ok(datos)
}

/// Searches `texto` (blocking: call it off the UI thread). `pagina` starts at 1.
pub fn buscar(texto: &str, pagina: u32) -> Result<Pagina, String> {
    if pagina <= 1 {
        limpiar_miniaturas();
    }
    let resp = agente(30)
        .get(API)
        .query("q", texto.trim())
        .query("license", "cc0,pdm")
        .query("aspect_ratio", "wide")
        .query("size", "large")
        .query("mature", "false")
        .query("page_size", &POR_PAGINA.to_string())
        .query("page", &pagina.max(1).to_string())
        .call()
        .map_err(error)?;
    pagina_de(&leer(resp, MAX_RESPUESTA)?)
}

/// Reads Openverse's answer, keeping only what can be used.
fn pagina_de(datos: &[u8]) -> Result<Pagina, String> {
    let v: serde_json::Value = serde_json::from_slice(datos).map_err(|e| e.to_string())?;
    let resultados = v["results"]
        .as_array()
        .ok_or("no results in the answer")?
        .iter()
        .filter_map(resultado)
        .collect();
    let paginas = v["page_count"].as_u64().unwrap_or(0).min(100) as u32;
    Ok(Pagina {
        resultados,
        paginas,
    })
}

fn resultado(v: &serde_json::Value) -> Option<Resultado> {
    let licencia = match v["license"].as_str()? {
        "cc0" => Licencia::Cc0,
        "pdm" => Licencia::DominioPublico,
        _ => return None,
    };
    if v["mature"].as_bool() == Some(true)
        || v["unstable__sensitivity"]
            .as_array()
            .is_some_and(|s| !s.is_empty())
    {
        return None;
    }
    let id = v["id"].as_str()?;
    if id.is_empty() || id.len() > 64 || !id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return None;
    }
    let https = |clave: &str| {
        v[clave]
            .as_str()
            .filter(|u| {
                u.starts_with("https://") && u.len() < 2048 && !u.contains(char::is_whitespace)
            })
            .map(str::to_owned)
    };
    let url = https("url")?;
    let miniatura = wikimedia(&url, 330).or_else(|| https("thumbnail"))?;
    let fuente =
        https("foreign_landing_url").unwrap_or_else(|| format!("https://openverse.org/image/{id}"));
    let titulo = titulo(v["title"].as_str().unwrap_or(""));
    if es_recorte(&titulo) || !se_abre(v["filetype"].as_str()) {
        return None;
    }
    let medida = |clave: &str| v[clave].as_u64().unwrap_or(0).min(u32::MAX as u64) as u32;
    Some(Resultado {
        id: id.to_owned(),
        titulo,
        autor: limpio(v["creator"].as_str().unwrap_or("")),
        sitio: sitio(v["source"].as_str().unwrap_or("")),
        licencia,
        fuente,
        url,
        miniatura,
        ancho: medida("width"),
        alto: medida("height"),
    })
}

/// Cut-outs (an illustration on a transparent background, a sticker, a vector) don't make a
/// background, and stock sites say so in the title.
fn es_recorte(titulo: &str) -> bool {
    const PALABRAS: [&str; 7] = [
        "png",
        "sticker",
        "stickers",
        "transparent",
        "vector",
        "clipart",
        "cutout",
    ];
    titulo
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|p| PALABRAS.contains(&p))
}

/// Can the picture be opened (PNG, JPEG or WebP)? Openverse doesn't always say.
fn se_abre(tipo: Option<&str>) -> bool {
    tipo.is_none_or(|t| {
        matches!(
            t.to_ascii_lowercase().as_str(),
            "jpg" | "jpeg" | "png" | "webp"
        )
    })
}

/// The site's name, for credits without an author.
fn sitio(fuente: &str) -> String {
    match fuente {
        "wikimedia" => "Wikimedia Commons".into(),
        "stocksnap" => "StockSnap".into(),
        "wordpress" => "WordPress Photo Directory".into(),
        "flickr" => "Flickr".into(),
        "nasa" => "NASA".into(),
        "rijksmuseum" => "Rijksmuseum".into(),
        "met" => "The Met".into(),
        otro => limpio(otro),
    }
}

/// One line, without control characters, at most 60 characters.
fn limpio(s: &str) -> String {
    let s: String = s
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    if s.chars().count() > 60 {
        s.chars().take(59).collect::<String>() + "…"
    } else {
        s
    }
}

/// The title without Wikimedia's «File:» and the file's extension.
fn titulo(s: &str) -> String {
    let s = s.trim();
    let s = s.strip_prefix("File:").unwrap_or(s);
    let s = match s.rsplit_once('.') {
        Some((nombre, ext))
            if matches!(
                ext.to_ascii_lowercase().as_str(),
                "jpg" | "jpeg" | "png" | "webp" | "tif" | "tiff"
            ) =>
        {
            nombre
        }
        _ => s,
    };
    limpio(s)
}

/// Wikimedia Commons' own rendition of `url`, `ancho` wide (it only makes some widths: 330,
/// 1920 and 3840 are among them). `None` if it isn't a Commons picture it can render.
fn wikimedia(url: &str, ancho: u32) -> Option<String> {
    let resto = url.strip_prefix("https://upload.wikimedia.org/wikipedia/commons/")?;
    let mut partes = resto.split('/');
    let (a, ab, nombre) = (partes.next()?, partes.next()?, partes.next()?);
    if partes.next().is_some() || a.len() != 1 || ab.len() != 2 || nombre.is_empty() {
        return None;
    }
    let ext = nombre.rsplit_once('.')?.1.to_ascii_lowercase();
    if !matches!(ext.as_str(), "jpg" | "jpeg" | "png") {
        return None;
    }
    Some(format!(
        "https://upload.wikimedia.org/wikipedia/commons/thumb/{a}/{ab}/{nombre}/{ancho}px-{nombre}"
    ))
}

/// What to download for the background: from Commons, a rendition big enough for Home (wider
/// for panoramas, which are cropped at the sides); otherwise the picture as Openverse gives it.
fn url_imagen(r: &Resultado) -> String {
    let panorama = u64::from(r.ancho) * u64::from(ALTO) > u64::from(r.alto) * u64::from(ANCHO);
    let ancho = if panorama { 3840 } else { 1920 };
    if r.ancho > ancho {
        if let Some(u) = wikimedia(&r.url, ancho) {
            return u;
        }
    }
    r.url.clone()
}

/// Where the thumbnails go (they're only for the search on screen).
fn carpeta_miniaturas() -> PathBuf {
    std::env::temp_dir().join("axolot-openverse")
}

/// Deletes thumbnails from earlier days.
fn limpiar_miniaturas() {
    let Ok(dir) = std::fs::read_dir(carpeta_miniaturas()) else {
        return;
    };
    for e in dir.flatten() {
        let vieja = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .is_some_and(|edad| edad > VIDA_MINIATURA);
        if vieja {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

fn bajar(url: &str, maximo: u64, segundos: u64) -> Result<Vec<u8>, String> {
    leer(agente(segundos).get(url).call().map_err(error)?, maximo)
}

/// Opens a downloaded picture (PNG, JPEG or WebP), with limits so a huge one can't take all
/// the memory.
fn abrir(datos: &[u8]) -> Result<image::DynamicImage, String> {
    let mut lector = image::ImageReader::new(std::io::Cursor::new(datos))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limites = image::Limits::default();
    limites.max_image_width = Some(12_000);
    limites.max_image_height = Some(12_000);
    limites.max_alloc = Some(600 * 1024 * 1024);
    lector.limits(limites);
    lector.decode().map_err(|e| e.to_string())
}

/// Writes `img` as a JPEG next to `destino` and then renames it, so a half-written file is
/// never used.
fn guardar_jpeg(img: &image::DynamicImage, destino: &Path, calidad: u8) -> Result<(), String> {
    let mut datos = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut datos, calidad)
        .encode_image(&img.to_rgb8())
        .map_err(|e| e.to_string())?;
    if let Some(dir) = destino.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.kind().to_string())?;
    }
    let parcial = destino.with_extension("parcial");
    std::fs::write(&parcial, &datos).map_err(|e| e.kind().to_string())?;
    std::fs::rename(&parcial, destino).map_err(|e| e.kind().to_string())
}

/// The thumbnail of `r`, downloaded and made small (blocking).
pub fn miniatura(r: &Resultado) -> Result<PathBuf, String> {
    let destino = carpeta_miniaturas().join(format!("{}.jpg", r.id));
    if destino.is_file() {
        return Ok(destino);
    }
    let img = abrir(&bajar(&r.miniatura, MAX_MINIATURA, 30)?)?;
    guardar_jpeg(
        &img.resize_to_fill(320, 180, FilterType::Triangle),
        &destino,
        85,
    )?;
    Ok(destino)
}

/// Downloads `r`, crops it to 1920×1080 and saves it as the profile's «Your image» (blocking).
/// Gives the file name for `plus/fondo_propio`.
pub fn usar(r: &Resultado, perfil: &str) -> Result<String, String> {
    let img = abrir(&bajar(&url_imagen(r), MAX_IMAGEN, 180)?)?;
    let temporal = carpeta_miniaturas().join(format!("{}-fondo.jpg", r.id));
    guardar_jpeg(
        &img.resize_to_fill(ANCHO, ALTO, FilterType::Lanczos3),
        &temporal,
        88,
    )?;
    let nombre = crate::fondos::copiar_propia(&temporal, perfil).map_err(|e| e.to_string());
    let _ = std::fs::remove_file(&temporal);
    nombre
}

#[cfg(test)]
mod tests {
    use super::*;

    const RESPUESTA: &str = r#"{"result_count": 3, "page_count": 12, "results": [
      {"id": "27cb3614-c990-4158-9a5b-1a2b3c4d5e6f", "title": "File:Turquoise mountain lake (Unsplash).jpg",
       "creator": "  Volker\n Schnebele ", "license": "cc0", "mature": false, "unstable__sensitivity": [],
       "url": "https://upload.wikimedia.org/wikipedia/commons/4/4c/Turquoise_mountain_lake_%28Unsplash%29.jpg",
       "thumbnail": "https://api.openverse.org/v1/images/27cb3614-c990-4158-9a5b-1a2b3c4d5e6f/thumb/",
       "foreign_landing_url": "https://commons.wikimedia.org/w/index.php?curid=61645387",
       "width": 6000, "height": 4000},
      {"id": "c8f4b8c9-29f1-446d-ad6c-c195ab72e721", "title": "City night", "creator": null,
       "license": "pdm", "mature": false, "source": "stocksnap", "filetype": "jpg",
       "url": "https://cdn.stocksnap.io/img-thumbs/960w/XDX2Y7KV0Q.jpg",
       "thumbnail": "https://api.openverse.org/v1/images/c8f4b8c9-29f1-446d-ad6c-c195ab72e721/thumb/",
       "foreign_landing_url": "http://stocksnap.io/photo/city-night-XDX2Y7KV0Q",
       "width": 3790, "height": 2529},
      {"id": "11111111-2222-3333-4444-555555555555", "title": "Not free", "license": "by",
       "url": "https://example.org/a.jpg", "thumbnail": "https://example.org/t.jpg", "width": 1, "height": 1},
      {"id": "../../x", "title": "Bad id", "license": "cc0",
       "url": "https://example.org/a.jpg", "thumbnail": "https://example.org/t.jpg"},
      {"id": "aaaaaaaa-2222-3333-4444-555555555555", "title": "Flagged", "license": "cc0",
       "unstable__sensitivity": ["sensitive_text"],
       "url": "https://example.org/a.jpg", "thumbnail": "https://example.org/t.jpg"},
      {"id": "bbbbbbbb-2222-3333-4444-555555555555", "title": "Plain http", "license": "cc0",
       "url": "http://example.org/a.jpg", "thumbnail": "https://example.org/t.jpg"},
      {"id": "cccccccc-2222-3333-4444-555555555555", "title": "Pencil pixel art png illustration",
       "license": "cc0", "source": "rawpixel", "filetype": "png",
       "url": "https://example.org/a.png", "thumbnail": "https://example.org/t.jpg"},
      {"id": "dddddddd-2222-3333-4444-555555555555", "title": "Pixel dog collage element", "license": "cc0",
       "source": "rawpixel", "filetype": "eps",
       "url": "https://example.org/a.jpg", "thumbnail": "https://example.org/t.jpg"}
    ]}"#;

    #[test]
    fn solo_quedan_las_libres_y_seguras() {
        let p = pagina_de(RESPUESTA.as_bytes()).unwrap();
        assert_eq!(p.paginas, 12);
        let ids: Vec<&str> = p.resultados.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "27cb3614-c990-4158-9a5b-1a2b3c4d5e6f",
                "c8f4b8c9-29f1-446d-ad6c-c195ab72e721"
            ]
        );
        let lago = &p.resultados[0];
        assert_eq!(lago.titulo, "Turquoise mountain lake (Unsplash)");
        assert_eq!(lago.autor, "Volker Schnebele");
        assert_eq!(lago.licencia, Licencia::Cc0);
        // Commons thumbnails come from Commons, at one of its widths.
        assert_eq!(
            lago.miniatura,
            "https://upload.wikimedia.org/wikipedia/commons/thumb/4/4c/Turquoise_mountain_lake_%28Unsplash%29.jpg/330px-Turquoise_mountain_lake_%28Unsplash%29.jpg"
        );
        assert!(url_imagen(lago).ends_with("/1920px-Turquoise_mountain_lake_%28Unsplash%29.jpg"));
        let ciudad = &p.resultados[1];
        assert_eq!(ciudad.licencia, Licencia::DominioPublico);
        assert!(ciudad.miniatura.starts_with("https://api.openverse.org/"));
        assert_eq!(url_imagen(ciudad), ciudad.url);
        // A source that isn't https goes to Openverse's page instead.
        assert_eq!(
            ciudad.fuente,
            "https://openverse.org/image/c8f4b8c9-29f1-446d-ad6c-c195ab72e721"
        );
        // Without an author, the credit names the site.
        assert_eq!(ciudad.credito().autor, "StockSnap");
        // Cut-outs and files that can't be opened were dropped (the last two).
        assert!(pagina_de(b"{}").is_err());
        assert!(pagina_de(b"<html>").is_err());
    }

    #[test]
    fn panoramas_y_otras_fuentes() {
        let mut r = pagina_de(RESPUESTA.as_bytes())
            .unwrap()
            .resultados
            .remove(0);
        r.ancho = 12_000;
        r.alto = 3_000;
        assert!(url_imagen(&r).contains("/3840px-"));
        r.ancho = 1_500;
        r.alto = 1_000;
        assert_eq!(url_imagen(&r), r.url, "already small: as it is");
        assert_eq!(
            wikimedia(
                "https://upload.wikimedia.org/wikipedia/commons/a/ab/x.tif",
                330
            ),
            None
        );
        assert_eq!(
            wikimedia(
                "https://upload.wikimedia.org/wikipedia/commons/thumb/a/ab/x.jpg/1px-x.jpg",
                330
            ),
            None
        );
        assert_eq!(
            wikimedia("https://example.org/wikipedia/commons/a/ab/x.jpg", 330),
            None
        );
    }

    #[test]
    fn titulos_y_nombres_limpios() {
        assert_eq!(titulo("File:Lake.JPG"), "Lake");
        assert_eq!(titulo("Dr. Strange"), "Dr. Strange");
        assert!(es_recorte("Pixel dog png sticker, transparent"));
        assert!(es_recorte("Ball clipart"));
        assert!(!es_recorte("Pixel art city at night"));
        assert!(!es_recorte("Pngwing lake"), "only whole words");
        assert!(se_abre(None) && se_abre(Some("JPG")) && !se_abre(Some("tiff")));
        assert_eq!(sitio("wikimedia"), "Wikimedia Commons");
        assert_eq!(sitio("some_new_site"), "some_new_site");
        assert_eq!(limpio("a\u{0}b\tc"), "ab c");
        let largo = "x".repeat(80);
        assert_eq!(limpio(&largo).chars().count(), 60);
    }

    #[test]
    fn la_busqueda_no_repite_resultados() {
        let mut b = Busqueda::default();
        b.sumar(1, pagina_de(RESPUESTA.as_bytes()).unwrap());
        b.sumar(2, pagina_de(RESPUESTA.as_bytes()).unwrap());
        assert_eq!(b.resultados.len(), 2);
        assert_eq!((b.pagina, b.paginas, b.estado), (2, 12, Estado::Listo));
        assert!(b.hay_mas());
    }

    /// A picture is cropped to Home's size and saved; a file that isn't a picture is refused.
    #[test]
    fn recorta_al_tamano_de_inicio() {
        let img = image::DynamicImage::new_rgb8(400, 300);
        let dir =
            std::env::temp_dir().join(format!("axolot-openverse-prueba-{}", std::process::id()));
        let destino = dir.join("prueba.jpg");
        guardar_jpeg(
            &img.resize_to_fill(ANCHO, ALTO, FilterType::Triangle),
            &destino,
            80,
        )
        .unwrap();
        let leida = abrir(&std::fs::read(&destino).unwrap()).unwrap();
        assert_eq!((leida.width(), leida.height()), (ANCHO, ALTO));
        assert!(abrir(b"not a picture").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Searches Openverse for real (network; `cargo test -- --ignored`).
    #[test]
    #[ignore]
    fn busca_de_verdad() {
        let p = buscar("mountain lake", 1).unwrap();
        assert!(!p.resultados.is_empty());
        let r = &p.resultados[0];
        let m = miniatura(r).unwrap();
        assert!(abrir(&std::fs::read(m).unwrap()).is_ok());
    }
}
