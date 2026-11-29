//! La marca de Axolot para el instalador: la paleta «Vice» (la de la app por defecto), las letras
//! Inter y Rubik y el ajolote. Todo sale de los mismos archivos que usa la app
//! (`crates/chiaki-ui/assets`), así el instalador se ve igual que Axolot.

use resvg::tiny_skia::{Pixmap, PixmapPaint, Transform};
use resvg::usvg;

/// Colores de «Vice» (`chiaki-settings/src/temas.rs`), en `0xRRGGBB`.
pub mod vice {
    pub const BG: u32 = 0x0D0A1F;
    pub const SIDEBAR: u32 = 0x08061A;
    pub const SURFACE: u32 = 0x161130;
    pub const SURFACE2: u32 = 0x211947;
    pub const ACCENT: u32 = 0xFF4F9A;
    pub const ACCENT_TEXT: u32 = 0x0D0A1F;
    pub const ACCENT_SOFT: u32 = 0xFF8CC0;
    pub const TEXT: u32 = 0xF3EEFF;
    pub const TEXT_SECONDARY: u32 = 0xB6A9D6;
    pub const TEXT_DISABLED: u32 = 0x6E6390;
    pub const SUCCESS: u32 = 0x3DD68C;
    pub const WARN: u32 = 0xFFD36E;
    pub const DANGER: u32 = 0xFF5C6C;
    pub const INFO: u32 = 0x22D3EE;
}

pub const INTER_REGULAR: &[u8] = include_bytes!("../../chiaki-ui/assets/fonts/Inter-Regular.ttf");
pub const INTER_MEDIUM: &[u8] = include_bytes!("../../chiaki-ui/assets/fonts/Inter-Medium.ttf");
pub const INTER_SEMIBOLD: &[u8] =
    include_bytes!("../../chiaki-ui/assets/fonts/Inter-SemiBold.ttf");
pub const INTER_BOLD: &[u8] = include_bytes!("../../chiaki-ui/assets/fonts/Inter-Bold.ttf");
pub const RUBIK_SEMIBOLD: &[u8] =
    include_bytes!("../../chiaki-ui/assets/fonts/Rubik-SemiBold.ttf");
pub const RUBIK_BOLD: &[u8] = include_bytes!("../../chiaki-ui/assets/fonts/Rubik-Bold.ttf");

/// El icono de la app (el mismo del exe).
pub const LOGO_ICO: &[u8] = include_bytes!("../../chiaki-ui/assets/logo.ico");

/// La plantilla del ajolote. Su bloque de colores ya es el de «Vice» (lo exige una prueba de
/// chiaki-ui), así que se usa tal cual.
const AJOLOTE: &str = include_str!("../../chiaki-ui/assets/mascota/ajolote.svg");

/// Qué parte del ajolote se dibuja (las mismas poses que `chiaki-ui/src/mascota.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pose {
    /// Entero, con el mando.
    Cuerpo,
    /// La cabeza con el gorrito.
    Cabeza,
}

impl Pose {
    fn caja(self) -> (&'static str, f32, f32) {
        match self {
            Pose::Cuerpo => ("80 46 896 990", 896.0, 990.0),
            Pose::Cabeza => ("-552 -452 1104 726", 1104.0, 726.0),
        }
    }

    fn grupo(self) -> &'static str {
        match self {
            Pose::Cuerpo => "cuerpo",
            Pose::Cabeza => "cabeza-gorro",
        }
    }
}

/// El SVG del ajolote en una pose: la caja y el grupo que se muestra, como hace la app.
pub fn ajolote_svg(pose: Pose) -> String {
    let (caja, ancho, alto) = pose.caja();
    let armado = (|| {
        let raiz = AJOLOTE.find("<svg")?;
        let raiz_fin = AJOLOTE[raiz..].find('>')? + raiz + 1;
        let defs = AJOLOTE.rfind("</defs>")?;
        let uso = AJOLOTE[defs..].find("href=\"#")? + defs + "href=\"#".len();
        let uso_fin = AJOLOTE[uso..].find('"')? + uso;
        let mut s = String::with_capacity(AJOLOTE.len() + 64);
        s.push_str(&format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{caja}\" width=\"{ancho}\" \
             height=\"{alto}\">"
        ));
        s.push_str(&AJOLOTE[raiz_fin..uso]);
        s.push_str(pose.grupo());
        s.push_str(&AJOLOTE[uso_fin..]);
        Some(s)
    })();
    armado.unwrap_or_else(|| AJOLOTE.to_owned())
}

/// Opciones de usvg con Inter y Rubik cargadas (para los textos de las imágenes del .msi).
pub fn opciones_svg() -> usvg::Options<'static> {
    let mut o = usvg::Options::default();
    for f in [INTER_REGULAR, INTER_SEMIBOLD, INTER_BOLD, RUBIK_SEMIBOLD, RUBIK_BOLD] {
        o.fontdb_mut().load_font_data(f.to_vec());
    }
    o
}

/// Dibuja `svg` dentro de un lienzo de `ancho × alto` px, encajado y centrado.
pub fn dibujar(svg: &str, ancho: u32, alto: u32) -> Result<Pixmap, String> {
    let arbol = usvg::Tree::from_str(svg, &opciones_svg()).map_err(|e| format!("svg: {e}"))?;
    let mut px = Pixmap::new(ancho.max(1), alto.max(1)).ok_or("svg: bad size")?;
    let t = arbol.size();
    let escala = (ancho as f32 / t.width()).min(alto as f32 / t.height());
    let dx = (ancho as f32 - t.width() * escala) / 2.0;
    let dy = (alto as f32 - t.height() * escala) / 2.0;
    resvg::render(
        &arbol,
        Transform::from_scale(escala, escala).post_translate(dx, dy),
        &mut px.as_mut(),
    );
    Ok(px)
}

/// Pega `encima` sobre `fondo` en `(x, y)`.
pub fn pegar(fondo: &mut Pixmap, encima: &Pixmap, x: i32, y: i32) {
    fondo.draw_pixmap(
        x,
        y,
        encima.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
}

/// El ajolote en PNG, encajado en `ancho × alto` px.
pub fn ajolote_png(pose: Pose, ancho: u32, alto: u32) -> Result<Vec<u8>, String> {
    dibujar(&ajolote_svg(pose), ancho, alto)?
        .encode_png()
        .map_err(|e| format!("png: {e}"))
}

/// Los símbolos chicos de la ventana del instalador.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Simbolo {
    /// Hace falta administrador (en el botón de instalar para todos).
    Escudo,
    /// La marca de las casillas.
    Marca,
    /// Terminó bien.
    Listo,
    Error,
    Aviso,
    Carpeta,
}

/// El SVG de un símbolo (24 × 24) de `color`; lo de dentro de los círculos va del fondo.
pub fn simbolo_svg(s: Simbolo, color: u32) -> String {
    let c = hex(color);
    let fondo = hex(vice::BG);
    let trazo = |d: &str, color: &str, ancho: f32| {
        format!(
            "<path d=\"{d}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"{ancho}\" \
             stroke-linecap=\"round\" stroke-linejoin=\"round\"/>"
        )
    };
    let cuerpo = match s {
        Simbolo::Escudo => format!(
            "<path d=\"M12 2.2 4.2 5.1v6.1c0 4.9 3.3 9.2 7.8 10.6 4.5-1.4 7.8-5.7 7.8-10.6V5.1z\" \
             fill=\"{c}\"/>"
        ),
        Simbolo::Marca => trazo("M5 12.5l4.5 4.5L19 7.5", &c, 3.2),
        Simbolo::Listo => format!(
            "<circle cx=\"12\" cy=\"12\" r=\"11\" fill=\"{c}\"/>{}",
            trazo("M6.8 12.4l3.4 3.4 7-7.2", &fondo, 2.4)
        ),
        Simbolo::Error => format!(
            "<circle cx=\"12\" cy=\"12\" r=\"11\" fill=\"{c}\"/>{}\
             <circle cx=\"12\" cy=\"17.3\" r=\"1.5\" fill=\"{fondo}\"/>",
            trazo("M12 6.3v7", &fondo, 2.6)
        ),
        Simbolo::Aviso => format!(
            "<path d=\"M10.3 3.4a2 2 0 0 1 3.4 0l8.4 14.6a2 2 0 0 1-1.7 3H3.6a2 2 0 0 1-1.7-3z\" \
             fill=\"{c}\"/>{}<circle cx=\"12\" cy=\"17.2\" r=\"1.4\" fill=\"{fondo}\"/>",
            trazo("M12 8.6v5", &fondo, 2.4)
        ),
        Simbolo::Carpeta => format!(
            "<path d=\"M3 6.6A1.6 1.6 0 0 1 4.6 5h4.6l2.1 2.1h8.1A1.6 1.6 0 0 1 21 8.7v8.7A1.6 \
             1.6 0 0 1 19.4 19H4.6A1.6 1.6 0 0 1 3 17.4z\" fill=\"{c}\"/>"
        ),
    };
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" width=\"24\" \
         height=\"24\">{cuerpo}</svg>"
    )
}

/// Un símbolo en PNG de `lado × lado` px.
pub fn simbolo_png(s: Simbolo, color: u32, lado: u32) -> Result<Vec<u8>, String> {
    dibujar(&simbolo_svg(s, color), lado, lado)?
        .encode_png()
        .map_err(|e| format!("png: {e}"))
}

/// `0xRRGGBB` → `#RRGGBB`.
pub fn hex(c: u32) -> String {
    format!("#{c:06X}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_ajolote_se_dibuja_en_las_dos_poses() {
        for pose in [Pose::Cuerpo, Pose::Cabeza] {
            let svg = ajolote_svg(pose);
            assert!(svg.starts_with("<svg xmlns"), "{pose:?}");
            assert!(svg.contains(&format!("href=\"#{}\"", pose.grupo())), "{pose:?}");
            let px = dibujar(&svg, 120, 120).unwrap();
            // Algo se pintó (no quedó transparente).
            let pintados = px.pixels().iter().filter(|p| p.alpha() > 0).count();
            assert!(pintados > 120 * 120 / 6, "{pose:?}: {pintados}");
            let png = ajolote_png(pose, 64, 64).unwrap();
            assert_eq!(&png[1..4], b"PNG");
        }
    }

    #[test]
    fn los_simbolos_se_dibujan() {
        for s in [
            Simbolo::Escudo,
            Simbolo::Marca,
            Simbolo::Listo,
            Simbolo::Error,
            Simbolo::Aviso,
            Simbolo::Carpeta,
        ] {
            let px = dibujar(&simbolo_svg(s, vice::ACCENT), 48, 48).unwrap();
            let pintados = px.pixels().iter().filter(|p| p.alpha() > 0).count();
            assert!(pintados > 48 * 48 / 10, "{s:?}: {pintados}");
            assert_eq!(&simbolo_png(s, vice::TEXT, 32).unwrap()[1..4], b"PNG");
        }
    }

    #[test]
    fn las_letras_se_leen() {
        let o = opciones_svg();
        let familias: Vec<String> = o
            .fontdb
            .faces()
            .flat_map(|f| f.families.iter().map(|(n, _)| n.clone()))
            .collect();
        assert!(familias.iter().any(|f| f == "Inter"), "{familias:?}");
        assert!(familias.iter().any(|f| f == "Rubik"), "{familias:?}");
    }
}
