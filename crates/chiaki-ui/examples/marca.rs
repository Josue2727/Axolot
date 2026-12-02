//! Extra: dibuja las imágenes de marca de `docs/marca` desde sus SVG, con resvg (el mismo motor
//! con que gpui dibuja los SVG de la app).
//!
//! - `banner.svg` → `banner-1280x640.png` (inglés) y `banner-es-1280x640.png` (español).
//! - `ia.svg` → `ia-en-1280x320.png` e `ia-es-1280x320.png`.
//! - El ajolote de la app (`assets/mascota/ajolote.svg`, colores de Vice) → `mascota-1024.png`
//!   (entero) y `cabeza-1024.png` (la cabeza con el gorrito).
//! - Steam library images in `crates/chiaki-ui/assets/steam`: the sunset (`assets/fondos/atardecer.png`)
//!   cropped as Valve's sizes ask, under `steam-capsula.svg`, `steam-portada.svg` (icon and name);
//!   `cabecera.png` is the sunset alone and `logo.png` is `steam-logo.svg` on transparent.
//!
//! El texto de cada idioma va en los SVG con `<switch>` y `systemLanguage`. Las tipografías son las
//! de la app (SIL Open Font License): Rubik para los títulos e Inter para el texto. Se cargan de
//! `assets/fonts`, así que no hace falta instalarlas y la imagen sale igual en cualquier equipo.
//!
//! Uso: `cargo run -p chiaki-ui --example marca`

use std::path::{Path, PathBuf};
use std::sync::Arc;

use chiaki_ui::mascota::{self, Pose};
use resvg::{tiny_skia, usvg};

fn main() {
    if let Err(e) = generar() {
        eprintln!("marca: {e}");
        std::process::exit(1);
    }
}

fn generar() -> Result<(), String> {
    let marca = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/marca");
    // Solo las fuentes de la app: con las del sistema, una Rubik instalada podría tapar a la de
    // assets/fonts y la imagen cambiaría según el equipo.
    let dir_fuentes = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/fonts");
    let mut fuentes = usvg::fontdb::Database::new();
    fuentes.load_fonts_dir(&dir_fuentes);
    for familia in ["Rubik", "Inter"] {
        if !fuentes
            .faces()
            .any(|f| f.families.iter().any(|(n, _)| n == familia))
        {
            return Err(format!("falta {familia} en {}", dir_fuentes.display()));
        }
    }
    let fuentes = Arc::new(fuentes);

    for (fuente, salidas) in [
        (
            "banner.svg",
            [
                ("en", "banner-1280x640.png"),
                ("es", "banner-es-1280x640.png"),
            ],
        ),
        (
            "ia.svg",
            [("en", "ia-en-1280x320.png"), ("es", "ia-es-1280x320.png")],
        ),
    ] {
        let ruta = marca.join(fuente);
        let datos = std::fs::read(&ruta).map_err(|e| format!("{}: {e}", ruta.display()))?;
        for (idioma, png) in salidas {
            let opciones = usvg::Options {
                resources_dir: Some(marca.clone()),
                languages: vec![idioma.to_owned()],
                fontdb: fuentes.clone(),
                ..Default::default()
            };
            let arbol = usvg::Tree::from_data(&datos, &opciones)
                .map_err(|e| format!("{}: {e}", ruta.display()))?;
            guardar(&dibujar(&arbol)?, &marca.join(png))?;
        }
    }

    let vice = chiaki_settings::temas::buscar("vice");
    let rosa = mascota::buscar("rosa");
    for (pose, ancho, alto, png) in [
        (Pose::Cuerpo, 1024, 1024, "mascota-1024.png"),
        (Pose::Cabeza, 1024, 640, "cabeza-1024.png"),
    ] {
        let svg = mascota::svg(pose, vice, rosa, ancho, alto);
        let arbol = usvg::Tree::from_str(&svg, &usvg::Options::default())
            .map_err(|e| format!("ajolote: {e}"))?;
        guardar(&dibujar(&arbol)?, &marca.join(png))?;
    }

    // Steam: (SVG on top, crop of the sunset as x, y, width, height, PNG). Sizes:
    // https://partner.steamgames.com/doc/store/assets/libraryassets
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    let atardecer = abrir_png(&assets.join("fondos/atardecer.png"))?;
    for (svg, recorte, png) in [
        (None, Some((0.0, 290.0, 1920.0, 620.0)), "cabecera.png"),
        (Some("steam-capsula.svg"), Some((0.0, 150.0, 1920.0, 897.0)), "capsula.png"),
        (Some("steam-portada.svg"), Some((1000.0, 0.0, 720.0, 1080.0)), "portada.png"),
        (Some("steam-logo.svg"), None, "logo.png"),
    ] {
        let arbol = match svg {
            Some(svg) => {
                let ruta = marca.join(svg);
                let datos = std::fs::read(&ruta).map_err(|e| format!("{}: {e}", ruta.display()))?;
                let opciones = usvg::Options {
                    resources_dir: Some(marca.clone()),
                    fontdb: fuentes.clone(),
                    ..Default::default()
                };
                Some(usvg::Tree::from_data(&datos, &opciones).map_err(|e| format!("{}: {e}", ruta.display()))?)
            }
            None => None,
        };
        let (w, h) = match (&arbol, recorte) {
            (Some(a), _) => (a.size().to_int_size().width(), a.size().to_int_size().height()),
            (None, Some((_, _, w, h))) => (w as u32, h as u32),
            (None, None) => return Err(format!("{png}: nothing to draw")),
        };
        let mut px = tiny_skia::Pixmap::new(w, h).ok_or("tamaño vacío")?;
        if let Some((x, y, rw, rh)) = recorte {
            let (sx, sy) = (w as f32 / rw, h as f32 / rh);
            px.draw_pixmap(
                0,
                0,
                atardecer.as_ref(),
                &tiny_skia::PixmapPaint {
                    quality: tiny_skia::FilterQuality::Bicubic,
                    ..Default::default()
                },
                tiny_skia::Transform::from_row(sx, 0.0, 0.0, sy, -x * sx, -y * sy),
                None,
            );
        }
        if let Some(arbol) = &arbol {
            resvg::render(arbol, tiny_skia::Transform::identity(), &mut px.as_mut());
        }
        guardar(&px, &assets.join("steam").join(png))?;
    }
    Ok(())
}

/// An 8-bit RGB or RGBA PNG as a pixmap.
fn abrir_png(ruta: &PathBuf) -> Result<tiny_skia::Pixmap, String> {
    let error = |e: &dyn std::fmt::Display| format!("{}: {e}", ruta.display());
    let archivo = std::fs::File::open(ruta).map_err(|e| error(&e))?;
    let mut lector = png::Decoder::new(std::io::BufReader::new(archivo))
        .read_info()
        .map_err(|e| error(&e))?;
    let mut datos = vec![0; lector.output_buffer_size()];
    let info = lector.next_frame(&mut datos).map_err(|e| error(&e))?;
    datos.truncate(info.buffer_size());
    let rgba: Vec<u8> = match (info.color_type, info.bit_depth) {
        (png::ColorType::Rgb, png::BitDepth::Eight) => datos
            .chunks_exact(3)
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect(),
        (png::ColorType::Rgba, png::BitDepth::Eight) => {
            // tiny-skia keeps premultiplied colors.
            datos
                .chunks_exact(4)
                .flat_map(|c| {
                    let m = |v: u8| ((u16::from(v) * u16::from(c[3]) + 127) / 255) as u8;
                    [m(c[0]), m(c[1]), m(c[2]), c[3]]
                })
                .collect()
        }
        otro => return Err(format!("{}: unsupported PNG {otro:?}", ruta.display())),
    };
    let tam = tiny_skia::IntSize::from_wh(info.width, info.height).ok_or("tamaño vacío")?;
    tiny_skia::Pixmap::from_vec(rgba, tam).ok_or_else(|| format!("{}: bad size", ruta.display()))
}

fn dibujar(arbol: &usvg::Tree) -> Result<tiny_skia::Pixmap, String> {
    let t = arbol.size().to_int_size();
    let mut px = tiny_skia::Pixmap::new(t.width(), t.height()).ok_or("tamaño vacío")?;
    resvg::render(arbol, tiny_skia::Transform::identity(), &mut px.as_mut());
    Ok(px)
}

/// PNG con compresión máxima; RGB si la imagen es opaca (pesa bastante menos), si no RGBA.
fn guardar(px: &tiny_skia::Pixmap, ruta: &Path) -> Result<(), String> {
    let error = |e: &dyn std::fmt::Display| format!("{}: {e}", ruta.display());
    let opaca = px.pixels().iter().all(|c| c.alpha() == 255);
    let mut datos = Vec::with_capacity(px.pixels().len() * 4);
    for c in px.pixels() {
        let c = c.demultiply();
        datos.extend([c.red(), c.green(), c.blue()]);
        if !opaca {
            datos.push(c.alpha());
        }
    }
    let archivo = std::fs::File::create(ruta).map_err(|e| error(&e))?;
    let mut png = png::Encoder::new(std::io::BufWriter::new(archivo), px.width(), px.height());
    png.set_color(if opaca {
        png::ColorType::Rgb
    } else {
        png::ColorType::Rgba
    });
    png.set_depth(png::BitDepth::Eight);
    png.set_compression(png::Compression::Best);
    png.set_adaptive_filter(png::AdaptiveFilterType::Adaptive);
    let mut escritor = png.write_header().map_err(|e| error(&e))?;
    escritor.write_image_data(&datos).map_err(|e| error(&e))?;
    escritor.finish().map_err(|e| error(&e))?;
    let kb = std::fs::metadata(ruta).map_err(|e| error(&e))?.len() / 1024;
    let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
    let carpeta = ruta
        .parent()
        .and_then(Path::file_name)
        .unwrap_or_default()
        .to_string_lossy();
    println!(
        "{carpeta}/{nombre}  {}×{}  {kb} KB",
        px.width(),
        px.height()
    );
    Ok(())
}
