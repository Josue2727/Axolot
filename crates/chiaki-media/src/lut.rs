// SPDX-License-Identifier: AGPL-3.0-only
// Extra: Axolot.
//! LUT 3D en formato `.cube` (Adobe/Resolve), para dar color a la imagen: la exportan DaVinci
//! Resolve, Photoshop, OBS y casi cualquier programa de etalonaje.
//!
//! El archivo trae `LUT_3D_SIZE N` y N³ filas `r g b` (0 a 1), con el rojo cambiando más rápido,
//! después el verde y después el azul: el mismo orden que una textura 3D (x, y, z). Solo se
//! aceptan dominios de 0 a 1 (los de casi todas); una LUT 1D no sirve para esto.

use std::path::Path;

/// Lo más grande que se acepta (las comunes son de 17, 33 o 65).
pub const TAM_MAXIMO: u32 = 129;
/// Un `.cube` de 129³ con 3 números por fila ocupa unos 60 MB; más que eso no es una LUT.
const BYTES_MAXIMOS: u64 = 80 * 1024 * 1024;

/// Una LUT 3D leída.
#[derive(Debug, Clone, PartialEq)]
pub struct Cubo {
    /// Puntos por eje (N).
    pub tam: u32,
    /// N³ colores, rojo más rápido, después verde y después azul.
    pub datos: Vec<[f32; 3]>,
    /// `TITLE` del archivo, si trae.
    pub titulo: Option<String>,
}

/// Por qué no se pudo leer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Leer(String),
    Grande,
    SinTam,
    Tam(u32),
    Lut1d,
    Dominio,
    Linea(usize),
    Cantidad { esperadas: usize, hay: usize },
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Leer(e) => write!(f, "could not read the file: {e}"),
            Error::Grande => write!(f, "file too large for a LUT"),
            Error::SinTam => write!(f, "no LUT_3D_SIZE"),
            Error::Tam(n) => write!(f, "LUT_3D_SIZE {n} out of range (2–{TAM_MAXIMO})"),
            Error::Lut1d => write!(f, "1D LUTs are not supported"),
            Error::Dominio => write!(f, "only the 0–1 domain is supported"),
            Error::Linea(n) => write!(f, "line {n} is not valid"),
            Error::Cantidad { esperadas, hay } => {
                write!(f, "{hay} colors instead of {esperadas}")
            }
        }
    }
}

impl std::error::Error for Error {}

/// Lee un `.cube` del disco.
pub fn abrir(ruta: &Path) -> Result<Cubo, Error> {
    let largo = std::fs::metadata(ruta)
        .map_err(|e| Error::Leer(e.to_string()))?
        .len();
    if largo > BYTES_MAXIMOS {
        return Err(Error::Grande);
    }
    let texto = std::fs::read(ruta).map_err(|e| Error::Leer(e.to_string()))?;
    leer(&String::from_utf8_lossy(&texto))
}

/// Lee el texto de un `.cube`.
pub fn leer(texto: &str) -> Result<Cubo, Error> {
    let mut tam: Option<u32> = None;
    let mut titulo = None;
    let mut datos: Vec<[f32; 3]> = Vec::new();
    for (i, linea) in texto.lines().enumerate() {
        let linea = linea.split('#').next().unwrap_or("").trim();
        if linea.is_empty() {
            continue;
        }
        let mut partes = linea.split_whitespace();
        let primera = partes.next().unwrap_or("");
        match primera {
            "TITLE" => {
                let t = linea["TITLE".len()..].trim().trim_matches('"').trim();
                if !t.is_empty() {
                    titulo = Some(t.to_owned());
                }
            }
            "LUT_3D_SIZE" => {
                let n: u32 = partes
                    .next()
                    .and_then(|v| v.parse().ok())
                    .ok_or(Error::Linea(i + 1))?;
                if !(2..=TAM_MAXIMO).contains(&n) {
                    return Err(Error::Tam(n));
                }
                tam = Some(n);
                datos.reserve((n as usize).pow(3));
            }
            "LUT_1D_SIZE" => return Err(Error::Lut1d),
            "DOMAIN_MIN" | "DOMAIN_MAX" => {
                let esperado = if primera == "DOMAIN_MIN" { 0.0 } else { 1.0 };
                let v: Vec<f32> = partes.filter_map(|p| p.parse().ok()).collect();
                if v.len() != 3 || v.iter().any(|x| (x - esperado).abs() > 1e-6) {
                    return Err(Error::Dominio);
                }
            }
            "LUT_3D_INPUT_RANGE" => {
                let v: Vec<f32> = partes.filter_map(|p| p.parse().ok()).collect();
                if v.len() != 2 || v[0].abs() > 1e-6 || (v[1] - 1.0).abs() > 1e-6 {
                    return Err(Error::Dominio);
                }
            }
            p if p.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.' || c == '+') => {
                let r: Option<f32> = p.parse().ok();
                let g: Option<f32> = partes.next().and_then(|v| v.parse().ok());
                let b: Option<f32> = partes.next().and_then(|v| v.parse().ok());
                match (r, g, b, partes.next()) {
                    (Some(r), Some(g), Some(b), None)
                        if r.is_finite() && g.is_finite() && b.is_finite() =>
                    {
                        datos.push([r, g, b]);
                    }
                    _ => return Err(Error::Linea(i + 1)),
                }
            }
            // Otras palabras clave (de Resolve u otros programas): no cambian la tabla.
            _ => {}
        }
    }
    let tam = tam.ok_or(Error::SinTam)?;
    let esperadas = (tam as usize).pow(3);
    if datos.len() != esperadas {
        return Err(Error::Cantidad {
            esperadas,
            hay: datos.len(),
        });
    }
    Ok(Cubo {
        tam,
        datos,
        titulo,
    })
}

impl Cubo {
    /// La que deja todo igual (para pruebas).
    pub fn identidad(tam: u32) -> Cubo {
        let n = tam as usize;
        let paso = 1.0 / (tam - 1) as f32;
        let mut datos = Vec::with_capacity(n * n * n);
        for b in 0..n {
            for g in 0..n {
                for r in 0..n {
                    datos.push([r as f32 * paso, g as f32 * paso, b as f32 * paso]);
                }
            }
        }
        Cubo {
            tam,
            datos,
            titulo: None,
        }
    }

    /// Para una textura `R16G16B16A16_UNORM` (4 por punto, alfa 1). Lo que se sale de 0–1 se
    /// recorta: la pantalla es SDR.
    pub fn rgba16(&self) -> Vec<u16> {
        let a = |v: f32| (v.clamp(0.0, 1.0) * 65535.0).round() as u16;
        self.datos
            .iter()
            .flat_map(|&[r, g, b]| [a(r), a(g), a(b), u16::MAX])
            .collect()
    }

    /// El color de la LUT para `rgb` (0–1), con interpolación trilineal: lo mismo que hace la
    /// GPU con la textura (para pruebas y para lo que se procese en la CPU).
    pub fn aplicar(&self, rgb: [f32; 3]) -> [f32; 3] {
        let n = self.tam as usize;
        let ultimo = (n - 1) as f32;
        let mut i0 = [0usize; 3];
        let mut f = [0f32; 3];
        for k in 0..3 {
            let x = rgb[k].clamp(0.0, 1.0) * ultimo;
            let base = x.floor().min(ultimo - 1.0);
            i0[k] = base as usize;
            f[k] = x - base;
        }
        let en = |r: usize, g: usize, b: usize| self.datos[r + g * n + b * n * n];
        let mut out = [0f32; 3];
        for (db, wb) in [(0, 1.0 - f[2]), (1, f[2])] {
            for (dg, wg) in [(0, 1.0 - f[1]), (1, f[1])] {
                for (dr, wr) in [(0, 1.0 - f[0]), (1, f[0])] {
                    let c = en(i0[0] + dr, i0[1] + dg, i0[2] + db);
                    let w = wr * wg * wb;
                    for k in 0..3 {
                        out[k] += c[k] * w;
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cubo_de(tam: u32, f: impl Fn([f32; 3]) -> [f32; 3]) -> String {
        let mut s = format!("# prueba\nTITLE \"Prueba\"\nLUT_3D_SIZE {tam}\nDOMAIN_MIN 0 0 0\n");
        for c in Cubo::identidad(tam).datos {
            let [r, g, b] = f(c);
            s += &format!("{r:.6} {g:.6} {b:.6}\n");
        }
        s
    }

    #[test]
    fn lee_una_lut() {
        let c = leer(&cubo_de(3, |[r, g, b]| [1.0 - r, 1.0 - g, 1.0 - b])).unwrap();
        assert_eq!(c.tam, 3);
        assert_eq!(c.datos.len(), 27);
        assert_eq!(c.titulo.as_deref(), Some("Prueba"));
        // Rojo más rápido: el segundo punto es (½, 0, 0) → invertido (½, 1, 1).
        assert_eq!(c.datos[1], [0.5, 1.0, 1.0]);
        let a = c.aplicar([0.25, 0.5, 1.0]);
        assert!((a[0] - 0.75).abs() < 1e-5 && (a[1] - 0.5).abs() < 1e-5 && a[2].abs() < 1e-5);
    }

    #[test]
    fn identidad_deja_todo_igual() {
        let c = leer(&cubo_de(17, |c| c)).unwrap();
        for rgb in [[0.0, 0.0, 0.0], [0.1, 0.5, 0.9], [1.0, 1.0, 1.0], [0.33, 0.66, 0.01]] {
            let a = c.aplicar(rgb);
            for k in 0..3 {
                assert!((a[k] - rgb[k]).abs() < 1e-5, "{rgb:?} → {a:?}");
            }
        }
        let t = c.rgba16();
        assert_eq!(t.len(), 17 * 17 * 17 * 4);
        assert_eq!(&t[t.len() - 4..], &[65535, 65535, 65535, 65535]);
    }

    #[test]
    fn rechaza_lo_que_no_sirve() {
        assert_eq!(leer("0 0 0\n"), Err(Error::SinTam));
        assert_eq!(leer("LUT_1D_SIZE 1024\n"), Err(Error::Lut1d));
        assert_eq!(leer("LUT_3D_SIZE 1\n"), Err(Error::Tam(1)));
        assert_eq!(leer("LUT_3D_SIZE 2\nDOMAIN_MAX 2 2 2\n"), Err(Error::Dominio));
        assert_eq!(
            leer("LUT_3D_SIZE 2\n0 0 0\n1 1 1\n"),
            Err(Error::Cantidad {
                esperadas: 8,
                hay: 2
            })
        );
        assert_eq!(leer("LUT_3D_SIZE 2\n0 0\n"), Err(Error::Linea(2)));
        assert_eq!(leer("LUT_3D_SIZE 2\n0 0 nan\n"), Err(Error::Linea(2)));
    }
}
