//! Turns the flat mascot drawings in `docs/marca/mascota` (PNG on a white background) into
//! vector art: the color-class SVG template that the app themes and the app icon.
//!
//! ```text
//! cargo run --release -- colors <drawing.png>        # the main colors, to fill a palette
//! cargo run --release -- build <folder> <ajolote.svg> # the app's template
//! cargo run --release -- icon <folder> <repo>         # logo.svg, the logo PNGs and the .ico
//! ```
//!
//! `build` reads `mascot-clean.png` (whole body), `head-cap.png` and `head-bare.png`; `icon`
//! reads `icon.png`. For each drawing:
//!
//! 1. every pixel takes the nearest color of the palette, so AI noise becomes flat colors;
//! 2. the white that touches the border becomes transparent;
//! 3. the outer band (5 px) takes the color of the figure just inside it, which removes the
//!    darker or lighter rim that soft edges leave, and lone pixels take the color around them;
//! 4. zones repaint a color in part of the drawing (the navy of the controller is the navy of
//!    the eyes);
//! 5. vtracer turns each color into shapes that don't overlap, and each shape gets the class of
//!    its role (`f-piel-alta`…), which the app replaces for each theme and skin color, or a fixed
//!    color.
//!
//! `build` prints each pose's viewBox for `Pose::caja` (in chiaki-ui and axolot-setup). Both
//! commands leave previews in the temporary folder: `<group>-preview.png` (the flat image) and
//! `<group>-svg.png` (the result on a dark and on a light background).

use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use image::{Rgba, RgbaImage};
use resvg::{tiny_skia, usvg};

/// How a color of the drawing is painted.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Pinta {
    /// A role of the template (`f-<role>`), colored by the app.
    Rol(&'static str),
    /// Always this color.
    Fijo(u32),
    /// The paper: transparent where it touches the border.
    Fondo,
}

/// How to read one family of drawings.
struct Estilo {
    /// The drawing's colors (sampled with `colors`) and how each one is painted.
    paleta: &'static [(u32, Pinta)],
    /// (group, from this y down, color of the palette, paint there).
    zonas: &'static [(&'static str, usize, u32, Pinta)],
    /// (gill, skin, rim colors): the image model leaves a soft rim of these colors around the
    /// light veins of the gills and tail; a rim pixel with more gill than skin around is gill.
    venas: Option<(u32, u32, &'static [u32])>,
    /// White inside the figure stays white (eye highlights) instead of taking the color around.
    blanco_dentro: bool,
}

/// The mascot (concept 2, flat, no outlines): its colors become the app's roles.
const MASCOTA: Estilo = Estilo {
    paleta: &[
        (0xFEFEFE, Pinta::Fondo),
        // Skin and its darker lines (arms, legs, brows).
        (0xFCB8CB, Pinta::Rol("piel-alta")),
        (0xE0568A, Pinta::Rol("piel-sombra")),
        // Gills and tail.
        (0xFB4C92, Pinta::Rol("branquia-medio")),
        // Eyes and mouth: two navies in the drawing (the zones give the controller its own).
        (0x0E0A24, Pinta::Rol("contorno")),
        (0x2A2058, Pinta::Rol("contorno")),
        // Tongue and tail stripes.
        (0xFC7A95, Pinta::Rol("mejilla")),
        // Cap, propeller and the controller's buttons (the same teal as the cap): fixed colors.
        (0xF9613C, Pinta::Fijo(0xF26A3D)),
        (0x25CED6, Pinta::Fijo(0x2CC6D3)),
        (0xFDC85B, Pinta::Fijo(0xF8C64E)),
    ],
    // The controller sits below the head, so its navies take the controller's roles (the app
    // turns them to the theme's hue); below the cap, its orange is the inside of the tongue.
    zonas: &[
        ("cuerpo", 520, 0x2A2058, Pinta::Rol("mando-a")),
        ("cuerpo", 520, 0x0E0A24, Pinta::Rol("mando-c")),
        ("cuerpo", 400, 0xF9613C, Pinta::Rol("mejilla")),
        ("cabeza-gorro", 560, 0xF9613C, Pinta::Rol("mejilla")),
        ("cabeza", 0, 0xF9613C, Pinta::Rol("mejilla")),
    ],
    venas: Some((0xFB4C92, 0xFCB8CB, &[0xE0568A, 0xFC7A95])),
    blanco_dentro: false,
};

/// The icon (concept 4, bold outline): fixed colors, the drawing's own.
const ICONO: Estilo = Estilo {
    paleta: &[
        (0xFEFEFE, Pinta::Fondo),
        (0xFDB4D2, Pinta::Fijo(0xFDB4D2)),
        (0x0D0828, Pinta::Fijo(0x120A2C)),
        (0x1A1632, Pinta::Fijo(0x1E1A3A)),
        (0x343152, Pinta::Fijo(0x3A3760)),
        (0xF26A9D, Pinta::Fijo(0xF26A9D)),
        (0xE776A5, Pinta::Fijo(0xE776A5)),
        (0x2CCCDE, Pinta::Fijo(0x2CCCDE)),
        (0xFDCD5D, Pinta::Fijo(0xFDCD5D)),
        (0xF96D4A, Pinta::Fijo(0xF96D4A)),
    ],
    zonas: &[],
    venas: None,
    blanco_dentro: true,
};

/// Poses of the template: (file, group).
const POSES: &[(&str, &str)] = &[
    ("mascot-clean.png", "cuerpo"),
    ("head-cap.png", "cabeza-gorro"),
    ("head-bare.png", "cabeza"),
];

/// Room around each pose for the sticker border (in drawing pixels).
const MARGEN: usize = 12;

/// Width of the outer band that takes the color of the figure inside it.
const BANDA: u8 = 5;

/// White areas inside the figure bigger than this (in pixels) are paper seen through it, not a
/// highlight (the eye highlights of the icon are about 125 px; the gap under its chin, 1000).
const HUECO: usize = 400;

/// White specks smaller than this (in pixels) are noise between two colors: they take the color
/// around them.
const MOTA: usize = 20;

/// Icon sizes up to this one show only the head with the cap (bigger, so it can be read).
const ICONO_CHICO: u32 = 32;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["colors", png] => colores(Path::new(png)),
        ["build", carpeta, salida] => armar(Path::new(carpeta), Path::new(salida)),
        ["icon", carpeta, repo] => icono(Path::new(carpeta), Path::new(repo)),
        _ => Err("usage: vectorizar colors <png> | build <folder> <ajolote.svg> | icon <folder> <repo>".into()),
    };
    if let Err(e) = r {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn abrir(png: &Path) -> Result<RgbaImage, String> {
    Ok(image::open(png).map_err(|e| format!("{}: {e}", png.display()))?.to_rgba8())
}

fn rgb(v: u32) -> [u8; 3] {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

/// sRGB → CIELAB (D65), to pick the nearest color the way an eye would.
fn lab([r, g, b]: [u8; 3]) -> [f32; 3] {
    let lin = |c: u8| {
        let c = c as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let (r, g, b) = (lin(r), lin(g), lin(b));
    let x = (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047;
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let z = (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883;
    let f = |t: f32| if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
    let (fx, fy, fz) = (f(x), f(y), f(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

fn distancia(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
}

/// The index of the nearest color.
fn cercano(c: [u8; 3], tintas: &[[f32; 3]]) -> usize {
    let l = lab(c);
    (0..tintas.len())
        .min_by(|&a, &b| distancia(l, tintas[a]).total_cmp(&distancia(l, tintas[b])))
        .unwrap_or(0)
}

/// The main colors of a drawing: 4 bits per channel, the 24 biggest groups with their mean.
fn colores(png: &Path) -> Result<(), String> {
    let img = abrir(png)?;
    let mut grupos: HashMap<u16, (u64, [u64; 3])> = HashMap::new();
    for p in img.pixels() {
        let [r, g, b, _] = p.0;
        let k = ((r as u16 >> 4) << 8) | ((g as u16 >> 4) << 4) | (b as u16 >> 4);
        let e = grupos.entry(k).or_default();
        e.0 += 1;
        e.1[0] += r as u64;
        e.1[1] += g as u64;
        e.1[2] += b as u64;
    }
    let total = img.pixels().len() as f64;
    let mut v: Vec<_> = grupos.into_values().collect();
    v.sort_by_key(|g| std::cmp::Reverse(g.0));
    for (n, s) in v.into_iter().take(24) {
        let m = |i: usize| s[i] / n;
        println!("#{:02X}{:02X}{:02X}  {:6.2} %", m(0), m(1), m(2), n as f64 * 100.0 / total);
    }
    Ok(())
}

/// A drawing as color indices (`None` = transparent).
struct Plano {
    w: usize,
    h: usize,
    t: Vec<Option<usize>>,
}

impl Plano {
    /// The 4 neighbors of a pixel.
    fn lados(&self, i: usize) -> impl Iterator<Item = usize> {
        let (x, y, w, h) = (i % self.w, i / self.w, self.w, self.h);
        [(x > 0).then(|| i - 1), (x + 1 < w).then(|| i + 1), (y > 0).then(|| i - w), (y + 1 < h).then(|| i + w)]
            .into_iter()
            .flatten()
    }

    /// The pixels around `i` within radius `r` (not `i` itself).
    fn alrededor(&self, i: usize, r: usize) -> impl Iterator<Item = usize> + '_ {
        let (x, y) = (i % self.w, i / self.w);
        let ys = y.saturating_sub(r)..=(y + r).min(self.h - 1);
        ys.flat_map(move |yy| {
            let xs = x.saturating_sub(r)..=(x + r).min(self.w - 1);
            xs.map(move |xx| yy * self.w + xx)
        })
        .filter(move |&j| j != i)
    }

    /// The opaque area: (x0, y0, x1, y1), x1/y1 exclusive.
    fn caja(&self) -> (usize, usize, usize, usize) {
        let mut c = (usize::MAX, usize::MAX, 0, 0);
        for (i, v) in self.t.iter().enumerate() {
            if v.is_some() {
                let (x, y) = (i % self.w, i / self.w);
                c = (c.0.min(x), c.1.min(y), c.2.max(x + 1), c.3.max(y + 1));
            }
        }
        c
    }
}

/// The most common color among `pixeles` (transparent ones not counted) and how many.
fn mayoria(t: &[Option<usize>], pixeles: impl Iterator<Item = usize>) -> Option<(usize, usize)> {
    let mut cuenta: HashMap<usize, usize> = HashMap::new();
    for j in pixeles {
        if let Some(c) = t[j] {
            *cuenta.entry(c).or_default() += 1;
        }
    }
    cuenta.into_iter().max_by_key(|&(c, n)| (n, usize::MAX - c))
}

fn indice(e: &Estilo, m: u32) -> usize {
    e.paleta.iter().position(|&(c, _)| c == m).expect("a color of the palette")
}

fn cuantizar(e: &Estilo, img: &RgbaImage) -> Plano {
    let tintas: Vec<[f32; 3]> = e.paleta.iter().map(|&(m, _)| lab(rgb(m))).collect();
    let mut cache: HashMap<[u8; 3], usize> = HashMap::new();
    let t = img
        .pixels()
        .map(|p| {
            let c = [p.0[0], p.0[1], p.0[2]];
            (p.0[3] >= 128).then(|| *cache.entry(c).or_insert_with(|| cercano(c, &tintas)))
        })
        .collect();
    Plano { w: img.width() as usize, h: img.height() as usize, t }
}

/// The paper that touches the border (4-connected) becomes transparent; paper inside the figure
/// stays white or takes the color around it.
fn quitar_fondo(e: &Estilo, p: &mut Plano) {
    let es_fondo = |v: Option<usize>| v.is_some_and(|i| e.paleta[i].1 == Pinta::Fondo);
    let (w, h) = (p.w, p.h);
    let mut cola: VecDeque<usize> = (0..w).flat_map(|x| [x, (h - 1) * w + x]).collect();
    cola.extend((0..h).flat_map(|y| [y * w, y * w + w - 1]));
    while let Some(i) = cola.pop_front() {
        if es_fondo(p.t[i]) {
            p.t[i] = None;
            let lados: Vec<usize> = p.lados(i).collect();
            cola.extend(lados);
        }
    }
    if e.blanco_dentro {
        // Big white areas inside are paper seen through the figure (between chin and hands):
        // transparent too. Highlights stay white, and specks take the color around them.
        let mut visto = vec![false; p.t.len()];
        for i in 0..p.t.len() {
            if visto[i] || !es_fondo(p.t[i]) {
                continue;
            }
            let mut region = vec![i];
            visto[i] = true;
            let mut k = 0;
            while k < region.len() {
                let lados: Vec<usize> = p.lados(region[k]).collect();
                for j in lados {
                    if !visto[j] && es_fondo(p.t[j]) {
                        visto[j] = true;
                        region.push(j);
                    }
                }
                k += 1;
            }
            if region.len() > HUECO {
                for j in region {
                    p.t[j] = None;
                }
            } else if region.len() < MOTA {
                let borde: Vec<usize> = region.iter().flat_map(|&j| p.alrededor(j, 1)).collect();
                let color = mayoria(&p.t, borde.into_iter().filter(|&j| !es_fondo(p.t[j])));
                for j in region {
                    p.t[j] = color.map(|(c, _)| c);
                }
            }
        }
        return;
    }
    for _ in 0..8 {
        let antes = p.t.clone();
        let mut quedan = false;
        for i in 0..antes.len() {
            if es_fondo(antes[i]) {
                let resto: Vec<usize> = p.alrededor(i, 1).filter(|&j| !es_fondo(antes[j])).collect();
                match mayoria(&antes, resto.into_iter()) {
                    Some((c, _)) => p.t[i] = Some(c),
                    None => quedan = true,
                }
            }
        }
        if !quedan {
            break;
        }
    }
}

/// Soft edges leave a rim of an in-between color (darker or lighter than the shape). The outer
/// band takes the colors of the figure just inside it, from the inside out; a detail that is
/// really there (as wide as the band or wider) keeps its color. Then the vein rims (see
/// [`Estilo::venas`]), and lone pixels take the color around them.
fn limpiar(e: &Estilo, p: &mut Plano) {
    // Distance to the transparent paper, up to BANDA + 1.
    let mut dist = vec![u8::MAX; p.t.len()];
    let mut cola = VecDeque::new();
    for i in 0..p.t.len() {
        if p.t[i].is_none() {
            dist[i] = 0;
            cola.push_back(i);
        }
    }
    while let Some(i) = cola.pop_front() {
        if dist[i] > BANDA {
            continue;
        }
        let lados: Vec<usize> = p.lados(i).collect();
        for j in lados {
            if dist[j] == u8::MAX {
                dist[j] = dist[i] + 1;
                cola.push_back(j);
            }
        }
    }
    for d in (1..=BANDA).rev() {
        let antes = p.t.clone();
        for i in 0..antes.len() {
            let Some(c) = antes[i] else { continue };
            if dist[i] != d {
                continue;
            }
            let dentro: Vec<usize> = p.alrededor(i, 4).filter(|&j| dist[j] > d).collect();
            let total = dentro.iter().filter(|&&j| antes[j].is_some()).count();
            let propios = dentro.iter().filter(|&&j| antes[j] == Some(c)).count();
            if total >= 4 && propios * 5 < total {
                if let Some((o, _)) = mayoria(&antes, dentro.into_iter()) {
                    p.t[i] = Some(o);
                }
            }
        }
    }
    if let Some((branquia, piel, bordes)) = e.venas {
        let (branquia, piel) = (indice(e, branquia), indice(e, piel));
        let bordes: Vec<usize> = bordes.iter().map(|&m| indice(e, m)).collect();
        let antes = p.t.clone();
        for i in 0..antes.len() {
            if antes[i].is_some_and(|c| bordes.contains(&c)) {
                let cerca: Vec<Option<usize>> = p.alrededor(i, 3).map(|j| antes[j]).collect();
                let de = |k: usize| cerca.iter().filter(|&&v| v == Some(k)).count();
                if de(branquia) > de(piel) {
                    p.t[i] = Some(branquia);
                }
            }
        }
    }
    for _ in 0..2 {
        let antes = p.t.clone();
        for i in 0..antes.len() {
            if antes[i].is_none() {
                continue;
            }
            if let Some((o, n)) = mayoria(&antes, p.alrededor(i, 1)) {
                if Some(o) != antes[i] && n >= 6 {
                    p.t[i] = Some(o);
                }
            }
        }
    }
}

/// The colors of one group: the palette, then one per zone (a color vtracer can tell apart).
fn tintas_de(e: &Estilo, grupo: &str) -> Vec<(u32, Pinta)> {
    let mut v: Vec<(u32, Pinta)> = e.paleta.to_vec();
    for (n, &(g, _, muestra, pinta)) in e.zonas.iter().enumerate() {
        if g == grupo {
            v.push((muestra ^ (n as u32 + 1), pinta));
        }
    }
    v
}

/// Repaints the zones of this group: indices past the palette are zone colors.
fn zonas(e: &Estilo, p: &mut Plano, grupo: &str) {
    let mut extra = e.paleta.len();
    for &(g, desde, muestra, _) in e.zonas {
        if g != grupo {
            continue;
        }
        let k = indice(e, muestra);
        for y in desde.min(p.h)..p.h {
            for x in 0..p.w {
                let i = y * p.w + x;
                if p.t[i] == Some(k) {
                    p.t[i] = Some(extra);
                }
            }
        }
        extra += 1;
    }
}

/// A drawing read, cleaned and repainted by zones, with its colors.
fn leer(e: &Estilo, png: &Path, grupo: &str) -> Result<(Plano, Vec<(u32, Pinta)>), String> {
    let mut p = cuantizar(e, &abrir(png)?);
    quitar_fondo(e, &mut p);
    limpiar(e, &mut p);
    zonas(e, &mut p, grupo);
    Ok((p, tintas_de(e, grupo)))
}

/// vtracer over the flat image → `<path>` elements with classes or fixed colors.
fn trazar(p: &Plano, tintas: &[(u32, Pinta)]) -> Result<(String, usize), String> {
    let mut img = vtracer::ColorImage::new_w_h(p.w, p.h);
    for (i, v) in p.t.iter().enumerate() {
        let c = match v {
            Some(k) => {
                let [r, g, b] = rgb(tintas[*k].0);
                visioncortex::Color::new_rgba(r, g, b, 255)
            }
            None => visioncortex::Color::new_rgba(0, 0, 0, 0),
        };
        img.set_pixel(i % p.w, i / p.w, &c);
    }
    let svg = vtracer::convert(
        img,
        vtracer::Config {
            color_mode: vtracer::ColorMode::Color,
            // Cutout: shapes don't overlap, so no shape gets a mixed color.
            hierarchical: vtracer::Hierarchical::Cutout,
            filter_speckle: 6,
            color_precision: 8,
            layer_difference: 1,
            mode: visioncortex::PathSimplifyMode::Spline,
            corner_threshold: 60,
            length_threshold: 4.0,
            max_iterations: 10,
            splice_threshold: 45,
            path_precision: Some(1),
        },
    )?;
    let labs: Vec<[f32; 3]> = tintas.iter().map(|&(m, _)| lab(rgb(m))).collect();
    let mut s = String::new();
    for camino in &svg.paths {
        let c = [camino.color.r, camino.color.g, camino.color.b];
        let k = tintas.iter().position(|&(m, _)| rgb(m) == c).unwrap_or_else(|| cercano(c, &labs));
        let (d, off) = camino.path.to_svg_string(true, visioncortex::PointF64::default(), Some(1));
        // A thin stroke of the same color closes the seams between neighboring shapes.
        let pinta = match tintas[k].1 {
            Pinta::Rol(r) => format!("class=\"f-{r} s-{r}\""),
            Pinta::Fijo(v) => format!("fill=\"#{v:06X}\" stroke=\"#{v:06X}\""),
            Pinta::Fondo => "fill=\"#FFFFFF\" stroke=\"#FFFFFF\"".to_owned(),
        };
        let mueve = if off.x == 0.0 && off.y == 0.0 {
            String::new()
        } else {
            format!(" transform=\"translate({},{})\"", off.x, off.y)
        };
        let _ = writeln!(s, "<path {pinta} d=\"{}\"{mueve}/>", d.trim());
    }
    Ok((s, svg.paths.len()))
}

/// Where previews go: the temporary folder, not next to the outputs (app assets).
fn previas() -> Result<PathBuf, String> {
    let d = std::env::temp_dir().join("vectorizar");
    std::fs::create_dir_all(&d).map_err(|e| format!("{}: {e}", d.display()))?;
    Ok(d)
}

/// The flat image as a PNG, to look at what was traced.
fn vista(p: &Plano, tintas: &[(u32, Pinta)], ruta: &Path) -> Result<(), String> {
    let mut img = RgbaImage::new(p.w as u32, p.h as u32);
    for (i, v) in p.t.iter().enumerate() {
        let c = match v {
            Some(k) => {
                let [r, g, b] = rgb(tintas[*k].0);
                Rgba([r, g, b, 255])
            }
            None => Rgba([0, 0, 0, 0]),
        };
        img.put_pixel((i % p.w) as u32, (i / p.w) as u32, c);
    }
    img.save(ruta).map_err(|e| format!("{}: {e}", ruta.display()))
}

/// The sticker border: a light edge (the lit skin) so the dark controller stands out on dark
/// themes. No glow.
const PEGATINA: &str = r#"<filter id="pegatina" x="-10%" y="-10%" width="120%" height="120%" color-interpolation-filters="sRGB">
<feMorphology in="SourceAlpha" operator="dilate" radius="7" result="dilatado"/>
<feFlood class="fl-piel-alta" result="color-borde"/>
<feComposite in="color-borde" in2="dilatado" operator="in" result="borde"/>
<feMerge><feMergeNode in="borde"/><feMergeNode in="SourceGraphic"/></feMerge>
</filter>"#;

fn armar(carpeta: &Path, salida: &Path) -> Result<(), String> {
    // The color block must stay exactly as the app's test expects: take it from the template
    // being replaced.
    let viejo = std::fs::read_to_string(salida).map_err(|e| format!("{}: {e}", salida.display()))?;
    let i = viejo.find("<style id=\"colores\">").ok_or("no color block in the old template")?;
    let j = viejo[i..].find("</style>").ok_or("unclosed color block")? + i + "</style>".len();
    let estilo = viejo[i..j].replace("\r\n", "\n");

    let previas = previas()?;
    println!("previews: {}", previas.display());
    let mut grupos = String::new();
    let mut cajas = Vec::new();
    for &(archivo, grupo) in POSES {
        let (p, tintas) = leer(&MASCOTA, &carpeta.join(archivo), grupo)?;
        let (x0, y0, x1, y1) = p.caja();
        let (x, y) = (x0 as i64 - MARGEN as i64, y0 as i64 - MARGEN as i64);
        let (w, h) = (x1 - x0 + 2 * MARGEN, y1 - y0 + 2 * MARGEN);
        let (caminos, n) = trazar(&p, &tintas)?;
        println!("{grupo}: viewBox \"{x} {y} {w} {h}\", {n} paths");
        vista(&p, &tintas, &previas.join(format!("{grupo}-preview.png")))?;
        let _ = write!(
            grupos,
            // The app looks for `<g id="…">` exactly: the stroke goes on an inner group.
            "<g id=\"{grupo}\">\n<g stroke-width=\"1.5\" stroke-linejoin=\"round\">\n{caminos}</g>\n</g>\n"
        );
        cajas.push((grupo, x, y, w, h));
    }

    // Opened on its own (or embedded in banner.svg and ia.svg), it shows the whole body in its box.
    let raiz = |&(_, x, y, w, h): &(&str, i64, i64, usize, usize)| {
        format!("viewBox=\"{x} {y} {w} {h}\" width=\"{}\" height=\"{}\"", w / 2, h / 2)
    };
    let cuerpo = raiz(&cajas[0]);
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" {cuerpo}>\n\
<!-- Axolot: the axolotl with a propeller cap and a controller. Made by docs/marca/vectorizar from\n\
     flat drawings (docs/marca/mascota/). Template: the colors come from the classes in the\n\
     \"colores\" style (f- fill, s- stroke, c- gradient stop, fl- filter flood), which the app\n\
     replaces for the theme and the chosen axolotl color (crates/chiaki-ui/src/mascota.rs).\n\
     The last <use> picks what is shown: #cuerpo (whole), #cabeza-gorro or #cabeza (heads). -->\n\
{estilo}\n<defs>\n{PEGATINA}\n{grupos}</defs>\n<use href=\"#cuerpo\" filter=\"url(#pegatina)\"/>\n</svg>\n"
    );
    std::fs::write(salida, &svg).map_err(|e| format!("{}: {e}", salida.display()))?;
    println!("{}", salida.display());
    for (grupo, x, y, w, h) in cajas {
        let pose = svg
            .replacen(&cuerpo, &format!("viewBox=\"{x} {y} {w} {h}\" width=\"{w}\" height=\"{h}\""), 1)
            .replace("<use href=\"#cuerpo\"", &format!("<use href=\"#{grupo}\""));
        previa(&pose, &previas.join(format!("{grupo}-svg.png")))?;
    }
    Ok(())
}

/// A square SVG drawn at `lado × lado` px.
fn dibujar(svg: &str, lado: u32) -> Result<tiny_skia::Pixmap, String> {
    let arbol = usvg::Tree::from_str(svg, &usvg::Options::default()).map_err(|e| e.to_string())?;
    let mut px = tiny_skia::Pixmap::new(lado, lado).ok_or("empty size")?;
    let escala = lado as f32 / arbol.size().width();
    resvg::render(&arbol, tiny_skia::Transform::from_scale(escala, escala), &mut px.as_mut());
    Ok(px)
}

/// The app icon from `icon.png`: `docs/marca/logo.svg` (vector, square), `axolot-1024.png`, the
/// app's `assets/logo.png` (512) and `assets/logo.ico` (256 to 16 px; also `docs/marca/axolot.ico`).
fn icono(carpeta: &Path, repo: &Path) -> Result<(), String> {
    let (p, tintas) = leer(&ICONO, &carpeta.join("icon.png"), "icono")?;
    let (x0, y0, x1, y1) = p.caja();
    // A square around the drawing with 3 % of room on each side.
    let lado = (x1 - x0).max(y1 - y0) as f32 * 1.06;
    let (cx, cy) = ((x0 + x1) as f32 / 2.0, (y0 + y1) as f32 / 2.0);
    let (x, y) = (cx - lado / 2.0, cy - lado / 2.0);
    let (caminos, n) = trazar(&p, &tintas)?;
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{x:.1} {y:.1} {lado:.1} {lado:.1}\" width=\"{lado:.0}\" height=\"{lado:.0}\">\n\
<!-- Axolot's icon. Made by docs/marca/vectorizar from docs/marca/mascota/icon.png. -->\n\
<g stroke-width=\"1.5\" stroke-linejoin=\"round\">\n{caminos}</g>\n</svg>\n"
    );
    // Small sizes: a square around the top of the drawing (cap, face and gills; the hands and
    // the controller are cut off).
    let corte = y0 + (y1 - y0) * 76 / 100;
    let mut arriba = (usize::MAX, 0);
    for (i, v) in p.t.iter().enumerate() {
        if v.is_some() && i / p.w < corte {
            arriba = (arriba.0.min(i % p.w), arriba.1.max(i % p.w + 1));
        }
    }
    // As tall as the head; the tips of the gills may be cut off at the sides.
    let lado_chico = (corte - y0) as f32 * 1.04;
    let (xc, yc) = ((arriba.0 + arriba.1) as f32 / 2.0 - lado_chico / 2.0, y0 as f32 - lado_chico * 0.02);
    let svg_chico = svg.replacen(
        &format!("viewBox=\"{x:.1} {y:.1} {lado:.1} {lado:.1}\""),
        &format!("viewBox=\"{xc:.1} {yc:.1} {lado_chico:.1} {lado_chico:.1}\""),
        1,
    );
    let previas = previas()?;
    vista(&p, &tintas, &previas.join("icono-preview.png"))?;
    let marca = repo.join("docs").join("marca");
    let assets = repo.join("crates").join("chiaki-ui").join("assets");
    let escribir = |ruta: PathBuf, datos: &[u8]| {
        std::fs::write(&ruta, datos).map_err(|e| format!("{}: {e}", ruta.display()))?;
        println!("{} ({} KB)", ruta.display(), datos.len() / 1024);
        Ok::<(), String>(())
    };
    escribir(marca.join("logo.svg"), svg.as_bytes())?;
    println!("  {n} paths");
    let png = |lado: u32| -> Result<Vec<u8>, String> { dibujar(&svg, lado)?.encode_png().map_err(|e| e.to_string()) };
    escribir(marca.join("axolot-1024.png"), &png(1024)?)?;
    escribir(assets.join("logo.png"), &png(512)?)?;
    // The .ico: 32-bit PNG entries, largest first (Windows Vista and later).
    let lados = [256u32, 128, 64, 48, 32, 24, 16];
    let mut entradas = Vec::new();
    for lado in lados {
        let datos = if lado <= ICONO_CHICO {
            dibujar(&svg_chico, lado)?.encode_png().map_err(|e| e.to_string())?
        } else {
            png(lado)?
        };
        std::fs::write(previas.join(format!("icono-{lado}.png")), &datos).map_err(|e| e.to_string())?;
        entradas.push((lado, datos));
    }
    let mut ico: Vec<u8> = Vec::new();
    ico.extend_from_slice(&[0, 0, 1, 0]);
    ico.extend_from_slice(&(entradas.len() as u16).to_le_bytes());
    let mut desp = 6 + 16 * entradas.len() as u32;
    for (lado, datos) in &entradas {
        let b = if *lado == 256 { 0 } else { *lado as u8 };
        ico.extend_from_slice(&[b, b, 0, 0]);
        ico.extend_from_slice(&1u16.to_le_bytes());
        ico.extend_from_slice(&32u16.to_le_bytes());
        ico.extend_from_slice(&(datos.len() as u32).to_le_bytes());
        ico.extend_from_slice(&desp.to_le_bytes());
        desp += datos.len() as u32;
    }
    for (_, datos) in &entradas {
        ico.extend_from_slice(datos);
    }
    escribir(assets.join("logo.ico"), &ico)?;
    escribir(marca.join("axolot.ico"), &ico)?;
    println!("previews: {}", previas.display());
    Ok(())
}

/// The template drawn twice, on a dark and on a light theme background, side by side.
fn previa(svg: &str, ruta: &Path) -> Result<(), String> {
    let arbol = usvg::Tree::from_str(svg, &usvg::Options::default()).map_err(|e| e.to_string())?;
    let t = arbol.size().to_int_size();
    let (w, h) = (t.width() as f32, t.height() as f32);
    let mut px = tiny_skia::Pixmap::new(t.width() * 2, t.height()).ok_or("empty size")?;
    for (x, (r, g, b)) in [(0.0, (0x14, 0x0F, 0x2E)), (w, (0xF4, 0xF1, 0xFA))] {
        let mut pintura = tiny_skia::Paint::default();
        pintura.set_color_rgba8(r, g, b, 255);
        let rect = tiny_skia::Rect::from_xywh(x, 0.0, w, h).ok_or("empty size")?;
        px.fill_rect(rect, &pintura, tiny_skia::Transform::identity(), None);
        resvg::render(&arbol, tiny_skia::Transform::from_translate(x, 0.0), &mut px.as_mut());
    }
    px.save_png(ruta).map_err(|e| format!("{}: {e}", ruta.display()))
}
