//! Extra: dibuja las imágenes de marca de `docs/marca` desde sus SVG, con resvg (el mismo motor
//! con que gpui dibuja los SVG de la app).
//!
//! - `banner.svg` → `banner-1280x640.png` (inglés) y `banner-es-1280x640.png` (español).
//! - `ia.svg` → `ia-en-1280x320.png` e `ia-es-1280x320.png`.
//! - El ajolote de la app (`assets/mascota/ajolote.svg`, colores de Vice) → `mascota-1024.png`
//!   (entero) y `cabeza-1024.png` (la cabeza con el gorrito).
//!
//! El texto de cada idioma va en los SVG con `<switch>` y `systemLanguage`. Las tipografías son las
//! de la app (SIL Open Font License): Rubik para los títulos e Inter para el texto. Se cargan de
//! `assets/fonts`, así que no hace falta instalarlas y la imagen sale igual en cualquier equipo.
//!
//! Uso: `cargo run -p chiaki-ui --example marca`

use std::path::Path;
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
    Ok(())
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
    println!(
        "docs/marca/{nombre}  {}×{}  {kb} KB",
        px.width(),
        px.height()
    );
    Ok(())
}
