//! Extra: plantillas SVG de varios colores (el ajolote y las consolas).
//!
//! `svg()` de gpui pinta un SVG en una sola tinta (usa el SVG como máscara). Para dibujos de
//! varios colores se usa `img()` con un SVG que gpui rasteriza con resvg. Las plantillas
//! (`assets/mascota/ajolote.svg`, `assets/consolas/consolas.svg`) son SVG normales que se
//! pueden abrir y editar; pintan con clases de color del bloque `<style id="colores">`:
//!
//! - `f-<rol>`: relleno, `s-<rol>`: trazo, `c-<rol>`: parada de degradado y `fl-<rol>`: color
//!   de un `feFlood`.
//!
//! Al servirlas se cambia ese bloque por los colores del tema, el `<svg>` de arriba por la caja
//! y el tamaño pedidos, y el último `<use>` (el que se ve) por el dibujo elegido.

use std::fmt::Write as _;

use gpui::{Hsla, Rgba};

/// Marca del bloque de colores de una plantilla.
const ESTILO: &str = "<style id=\"colores\">";
/// Lo que muestra la plantilla: el último `<use>`, después de `</defs>`.
const USO: &str = "<use href=\"#";

/// Las reglas CSS de cada rol (`f-`, `s-`, `c-`, `fl-`), una línea por rol.
pub(crate) fn estilo<'a>(roles: impl IntoIterator<Item = (&'a str, u32)>) -> String {
    let mut css = String::from("\n");
    for (rol, v) in roles {
        let _ = writeln!(
            css,
            ".f-{rol}{{fill:#{v:06X}}}.s-{rol}{{stroke:#{v:06X}}}\
             .c-{rol}{{stop-color:#{v:06X}}}.fl-{rol}{{flood-color:#{v:06X}}}"
        );
    }
    css
}

/// El bloque de colores de una plantilla (sin la etiqueta).
#[cfg(test)]
pub(crate) fn estilo_de(plantilla: &str) -> Option<&str> {
    let i = plantilla.find(ESTILO)? + ESTILO.len();
    let j = plantilla[i..].find("</style>")? + i;
    Some(&plantilla[i..j])
}

/// La plantilla con la caja `caja` (viewBox), `ancho × alto` px, los colores `css` y mostrando
/// `#grupo`. Si a la plantilla le falta alguna marca se devuelve tal cual (las pruebas lo
/// impiden).
pub(crate) fn armar(
    plantilla: &str,
    caja: &str,
    ancho: u32,
    alto: u32,
    css: &str,
    grupo: &str,
) -> String {
    let partes = (|| {
        let raiz_fin = plantilla.find("<svg")?;
        let raiz_fin = plantilla[raiz_fin..].find('>')? + raiz_fin + 1;
        let est_ini = plantilla.find(ESTILO)? + ESTILO.len();
        let est_fin = plantilla[est_ini..].find("</style>")? + est_ini;
        let defs = plantilla.rfind("</defs>")?;
        let uso_ini = plantilla[defs..].find(USO)? + defs + USO.len();
        let uso_fin = plantilla[uso_ini..].find('"')? + uso_ini;
        (raiz_fin <= est_ini && est_fin <= defs)
            .then_some((raiz_fin, est_ini, est_fin, uso_ini, uso_fin))
    })();
    let Some((raiz_fin, est_ini, est_fin, uso_ini, uso_fin)) = partes else {
        return plantilla.to_owned();
    };
    let mut s = String::with_capacity(plantilla.len() + css.len());
    let _ = write!(
        s,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{caja}\" width=\"{ancho}\" height=\"{alto}\">"
    );
    s.push_str(&plantilla[raiz_fin..est_ini]);
    s.push_str(css);
    s.push_str(&plantilla[est_fin..uso_ini]);
    s.push_str(grupo);
    s.push_str(&plantilla[uso_fin..]);
    s
}

/// `ancho × alto` de una ruta `…/<ancho>x<alto>.svg`, de 1 a 2048 px.
pub(crate) fn medida(nombre: &str) -> Option<(u32, u32)> {
    let (a, b) = nombre.strip_suffix(".svg")?.split_once('x')?;
    let (a, b) = (a.parse::<u32>().ok()?, b.parse::<u32>().ok()?);
    ((1..=2048).contains(&a) && (1..=2048).contains(&b)).then_some((a, b))
}

/// Tamaño en px para la ruta (redondeado, mínimo 1).
pub(crate) fn px_entero(v: f32) -> u32 {
    v.round().clamp(1.0, 2048.0) as u32
}

/// Clases que usa una plantilla (`class="a b"`), sin repetir.
#[cfg(test)]
pub(crate) fn clases(plantilla: &str) -> std::collections::BTreeSet<&str> {
    let mut v = std::collections::BTreeSet::new();
    let mut resto = plantilla;
    while let Some(i) = resto.find("class=\"") {
        resto = &resto[i + 7..];
        let j = resto.find('"').unwrap_or(resto.len());
        v.extend(resto[..j].split_whitespace());
        resto = &resto[j..];
    }
    v
}

// --- Colores ---------------------------------------------------------------------------------

pub(crate) fn hsla(v: u32) -> Hsla {
    gpui::rgb(v).into()
}

pub(crate) fn hex(c: Hsla) -> u32 {
    let r: Rgba = c.into();
    let b = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u32;
    (b(r.r) << 16) | (b(r.g) << 8) | b(r.b)
}

/// `v` con la luminosidad (HSL) subida o bajada `delta`.
pub(crate) fn con_luz(v: u32, delta: f32) -> u32 {
    let c = hsla(v);
    hex(Hsla {
        l: (c.l + delta).clamp(0.0, 1.0),
        ..c
    })
}

/// Mezcla en RGB: `t = 0` da `a`, `t = 1` da `b`.
pub(crate) fn mezclar(a: u32, b: u32, t: f32) -> u32 {
    let canal = |d: u32| {
        let (x, y) = (((a >> d) & 0xFF) as f32, ((b >> d) & 0xFF) as f32);
        ((x + (y - x) * t).round().clamp(0.0, 255.0) as u32) << d
    };
    canal(16) | canal(8) | canal(0)
}

/// Contraste WCAG 2.x entre dos colores `0xRRGGBB`.
#[cfg(test)]
pub(crate) fn contraste(a: u32, b: u32) -> f64 {
    let lum = |v: u32| {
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
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Rasteriza un SVG con resvg (lo mismo que hace gpui con `img()`), a `escala` × su tamaño.
#[cfg(test)]
pub(crate) fn rasterizar(svg: &str, escala: f32) -> resvg::tiny_skia::Pixmap {
    let arbol = resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default())
        .expect("el SVG se puede leer");
    let t = arbol.size();
    let mut px = resvg::tiny_skia::Pixmap::new(
        (t.width() * escala).ceil() as u32,
        (t.height() * escala).ceil() as u32,
    )
    .expect("tamaño válido");
    resvg::render(
        &arbol,
        resvg::tiny_skia::Transform::from_scale(escala, escala),
        &mut px.as_mut(),
    );
    px
}

/// Guarda un PNG de revisión si está puesta `AXOLOT_SVG_PNG` (carpeta). Solo para pruebas.
#[cfg(test)]
pub(crate) fn guardar_revision(nombre: &str, px: &resvg::tiny_skia::Pixmap) {
    if let Some(dir) = std::env::var_os("AXOLOT_SVG_PNG") {
        let dir = std::path::PathBuf::from(dir);
        let _ = std::fs::create_dir_all(&dir);
        px.save_png(dir.join(format!("{nombre}.png")))
            .expect("se puede guardar el PNG de revisión");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINI: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\" width=\"5\" height=\"5\">\n\
        <!-- comentario con <style> y <use href=\"#nada\"/> -->\n\
        <style id=\"colores\">.f-a{fill:#000000}</style>\n\
        <defs><rect id=\"uno\" class=\"f-a\" width=\"10\" height=\"10\"/><circle id=\"dos\" class=\"f-a\" r=\"3\"/></defs>\n\
        <use href=\"#uno\"/>\n</svg>\n";

    #[test]
    fn armar_cambia_caja_colores_y_dibujo() {
        let css = estilo([("a", 0x12ABEF)]);
        let s = armar(MINI, "1 2 3 4", 30, 40, &css, "dos");
        assert!(s.starts_with(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"1 2 3 4\" width=\"30\" height=\"40\">"
        ));
        assert!(s.contains(".f-a{fill:#12ABEF}"));
        assert!(!s.contains("#000000"));
        assert!(s.contains("<use href=\"#dos\"/>"));
        // El comentario no se toca.
        assert!(s.contains("<use href=\"#nada\"/>"));
        assert_eq!(estilo_de(&s), Some(css.as_str()));
        // Sin marcas, la plantilla sale igual.
        assert_eq!(armar("<svg/>", "0 0 1 1", 1, 1, &css, "x"), "<svg/>");
    }

    #[test]
    fn medidas_validas() {
        assert_eq!(medida("64x40.svg"), Some((64, 40)));
        assert_eq!(medida("0x40.svg"), None);
        assert_eq!(medida("64x40.png"), None);
        assert_eq!(medida("99999x1.svg"), None);
        assert_eq!(medida("ax1.svg"), None);
        assert_eq!(px_entero(63.6), 64);
        assert_eq!(px_entero(0.0), 1);
    }

    #[test]
    fn colores() {
        assert_eq!(hex(hsla(0x211947)), 0x211947);
        assert_eq!(mezclar(0x000000, 0xFFFFFF, 0.5), 0x808080);
        assert_eq!(mezclar(0x102030, 0x405060, 0.0), 0x102030);
        assert!(hsla(con_luz(0x211947, 0.1)).l > hsla(0x211947).l);
        assert!((contraste(0xFFFFFF, 0x000000) - 21.0).abs() < 1e-6);
        assert_eq!(
            clases("<a class=\"x y\"/><b class=\"y z\"/>")
                .into_iter()
                .collect::<Vec<_>>(),
            ["x", "y", "z"]
        );
    }
}
