// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Extra: the user's RetroArch shader presets (`.slangp`: CRT-Royale, xBR, ScaleFX…) in the
//! capture card viewer, through librashader (MPL-2.0). The preset is read and compiled when it's
//! chosen (big ones take a few seconds) and then runs on every frame of the RGB picture.
//!
//! Nothing is cached on disk (librashader's cache would write outside Axolot's folders), and the
//! logs only show the file name: the full path carries the Windows account name.

use std::path::Path;
use std::time::Instant;

use librashader::presets::{ShaderFeatures, ShaderPreset};
use librashader::runtime::d3d11::{FilterChain, FilterChainOptions};
use librashader::runtime::{Size, Viewport};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Device, ID3D11DeviceContext, ID3D11RenderTargetView, ID3D11ShaderResourceView,
};

/// The file name of `ruta`, for logs and notices.
pub fn nombre(ruta: &str) -> String {
    Path::new(ruta)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// `texto` with every `de` replaced by `a`, ignoring ASCII case (Windows paths come in any case).
fn reemplazar(texto: &str, de: &str, a: &str) -> String {
    if de.is_empty() {
        return texto.to_owned();
    }
    let (bajo, buscado) = (texto.to_ascii_lowercase(), de.to_ascii_lowercase());
    let mut fuera = String::with_capacity(texto.len());
    let mut desde = 0;
    while let Some(i) = bajo[desde..].find(&buscado) {
        fuera.push_str(&texto[desde..desde + i]);
        fuera.push_str(a);
        desde += i + buscado.len();
    }
    fuera.push_str(&texto[desde..]);
    fuera
}

/// An error text without the preset's folder, the user's folder or the account name. librashader
/// names the files it couldn't read, sometimes as Rust's `Debug` writes paths (`\\?\C:\…`
/// with every backslash doubled), so each folder goes out as written, with the other slash and
/// escaped; then the account name, wherever it's left.
fn limpiar(texto: &str, ruta: &str) -> String {
    let mut t = texto.to_owned();
    let carpeta = Path::new(ruta)
        .parent()
        .and_then(|p| p.to_str())
        .unwrap_or_default()
        .to_owned();
    let perfil = std::env::var("USERPROFILE").unwrap_or_default();
    for c in [carpeta, perfil] {
        if c.len() < 3 {
            continue;
        }
        let invertida = c.replace('/', "\\");
        for v in [
            invertida.replace('\\', "\\\\"),
            invertida,
            c.replace('\\', "/"),
            c,
        ] {
            t = reemplazar(&t, &v, "…");
        }
    }
    if let Ok(cuenta) = std::env::var("USERNAME")
        && cuenta.len() >= 3
    {
        t = reemplazar(&t, &cuenta, "…");
    }
    solo_nombres(&t)
}

/// Every quoted path in `texto` cut down to its file name: a preset also reaches for files outside
/// its own folder (`../../blurs/…`), and those folders stay out of the notices and the logs too.
fn solo_nombres(texto: &str) -> String {
    let mut fuera = String::with_capacity(texto.len());
    let mut partes = texto.split('"');
    fuera.push_str(partes.next().unwrap_or_default());
    for (i, parte) in partes.enumerate() {
        fuera.push('"');
        if i % 2 == 0 && parte.contains(['\\', '/']) {
            fuera.push_str(parte.rsplit(['\\', '/']).next().unwrap_or_default());
        } else {
            fuera.push_str(parte);
        }
    }
    fuera
}

/// Reads a preset without compiling it (Settings checks the file before keeping it): the number
/// of passes, or the error.
pub fn revisar(ruta: &Path) -> Result<usize, String> {
    let texto = ruta.to_string_lossy();
    if !ruta
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("slangp"))
    {
        return Err("not a .slangp preset".to_owned());
    }
    match ShaderPreset::try_parse(ruta, ShaderFeatures::NONE) {
        Ok(p) if p.passes.is_empty() => Err("the preset has no passes".to_owned()),
        Ok(p) => Ok(p.passes.len()),
        Err(e) => Err(limpiar(&e.to_string(), &texto)),
    }
}

/// The loaded preset.
#[derive(Default)]
pub struct Slang {
    /// The preset in use (or the one that failed), so it's only loaded again when it changes.
    ruta: String,
    cadena: Option<FilterChain>,
    cuadros: usize,
}

impl Slang {
    /// Loads `ruta` unless it's the one already loaded (`""` = none). Returns the error text
    /// (without the path) when it couldn't be loaded.
    pub fn poner(&mut self, disp: &ID3D11Device, ruta: &str) -> Option<String> {
        if self.ruta == ruta {
            return None;
        }
        self.ruta = ruta.to_owned();
        self.cadena = None;
        self.cuadros = 0;
        if ruta.is_empty() {
            return None;
        }
        let archivo = nombre(ruta);
        let inicio = Instant::now();
        let opciones = FilterChainOptions {
            force_no_mipmaps: false,
            disable_cache: true,
        };
        // SAFETY: a live device; librashader only creates its own resources on it.
        let cargada = unsafe {
            FilterChain::load_from_path(ruta, ShaderFeatures::NONE, disp, Some(&opciones))
        };
        match cargada {
            Ok(c) => {
                tracing::info!(
                    "capture: shader preset {archivo:?} loaded in {} ms",
                    inicio.elapsed().as_millis()
                );
                self.cadena = Some(c);
                None
            }
            Err(e) => {
                let e = limpiar(&e.to_string(), ruta);
                tracing::warn!("capture: could not load the shader preset {archivo:?}: {e}");
                Some(e)
            }
        }
    }

    pub fn listo(&self) -> bool {
        self.cadena.is_some()
    }

    /// Draws `entrada` (the RGB picture) through the preset into `rtv`, in `caja` (x, y, width,
    /// height). `false` if there's no preset or it failed (then the viewer draws as usual; after
    /// a failure the preset is dropped until it's chosen again).
    pub fn dibujar(
        &mut self,
        ctx: &ID3D11DeviceContext,
        entrada: &ID3D11ShaderResourceView,
        rtv: &ID3D11RenderTargetView,
        caja: (f32, f32, f32, f32),
    ) -> bool {
        let Some(c) = self.cadena.as_mut() else {
            return false;
        };
        let (w, h) = (caja.2.max(1.0) as u32, caja.3.max(1.0) as u32);
        let vista = Viewport {
            x: caja.0,
            y: caja.1,
            mvp: None,
            output: rtv,
            size: Size::new(w, h),
        };
        // SAFETY: the input, the target and the context belong to the device the chain was
        // created on.
        let r = unsafe { c.frame(Some(ctx), entrada, &vista, self.cuadros, None) };
        self.cuadros = self.cuadros.wrapping_add(1);
        // Its passes leave their inputs bound: the RGB picture may be the next frame's target.
        // SAFETY: the viewer's immediate context, on its thread.
        unsafe { ctx.PSSetShaderResources(0, Some(&[const { None }; 16])) };
        match r {
            Ok(()) => true,
            Err(e) => {
                tracing::warn!(
                    "capture: the shader preset {:?} failed: {}",
                    nombre(&self.ruta),
                    limpiar(&e.to_string(), &self.ruta)
                );
                self.cadena = None;
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The paths in librashader's errors (as written, with the other slash or escaped by `Debug`)
    /// and the account name don't reach the logs or the notices.
    #[test]
    fn los_errores_no_llevan_la_ruta() {
        let perfil = std::env::var("USERPROFILE").unwrap_or_else(|_| r"C:\Users\alguien".into());
        let ruta = format!(r"{perfil}\Shaders\crt\royale.slangp");
        let escapada = format!(
            "{:?}",
            Path::new(&format!(r"\\?\{perfil}\Shaders\include\curvatura.h"))
        );
        let otra = format!(r"{}\include\x.h", perfil.to_ascii_uppercase());
        for texto in [
            format!("io error on file {escapada}"),
            format!("missing {ruta}"),
            format!("missing {}", ruta.replace('\\', "/")),
            format!("missing {otra}"),
        ] {
            let limpio = limpiar(&texto, &ruta);
            let bajo = limpio.to_ascii_lowercase();
            assert!(!bajo.contains(&perfil.to_ascii_lowercase()), "{limpio}");
            let escapado = perfil.replace('\\', r"\\").to_ascii_lowercase();
            assert!(!bajo.contains(&escapado), "{limpio}");
            if let Ok(cuenta) = std::env::var("USERNAME") {
                assert!(!bajo.contains(&cuenta.to_ascii_lowercase()), "{limpio}");
            }
        }
        let hermana = format!(
            "io error on file {:?}: not found",
            Path::new(r"D:\Juegos\shaders\blurs\blur9.slang")
        );
        assert_eq!(
            limpiar(&hermana, r"D:\Juegos\shaders\crt\royale.slangp"),
            r#"io error on file "blur9.slang": not found"#
        );
        assert_eq!(reemplazar(r"A\B y a\b", r"a\b", "x"), "x y x");
        assert_eq!(nombre(&ruta), "royale.slangp");
    }
}
