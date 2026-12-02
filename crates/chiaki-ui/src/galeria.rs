//! Extra: the backgrounds gallery. Real photos and paintings that are CC0 or in the public domain
//! (from Wikimedia Commons and the WordPress Photo Directory), picked by hand. The exe carries a
//! small preview of each one; the full picture (a 1920×1080 JPEG) is downloaded from the docs site
//! the first time it's used, checked against its SHA-256 and kept in the data folder. The table of
//! pictures is in [`crate::fondos::FONDOS`].

use std::io::Read as _;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use chiaki_i18n::t;
use sha2::{Digest as _, Sha256};

/// Where the pictures are published (the docs site; `CREDITS.txt` is next to them).
pub const URL_BASE: &str = "https://docs.mjosue.me/fondos/";

/// Under what terms the picture can be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Licencia {
    /// Creative Commons Zero: the author gave up their rights.
    Cc0,
    /// Public domain (an old painting, or a work of the US government such as NASA's).
    DominioPublico,
}

impl Licencia {
    pub fn texto(self) -> &'static str {
        match self {
            Licencia::Cc0 => "CC0",
            Licencia::DominioPublico => t!("galeria.dominio_publico"),
        }
    }
}

/// A picture of the gallery.
pub struct Foto {
    /// The file name on the docs site and in the data folder.
    pub archivo: &'static str,
    /// Its size and SHA-256 (hex).
    pub bytes: u64,
    pub sha256: &'static str,
    /// Who made it, as the source credits them.
    pub autor: &'static str,
    pub licencia: Licencia,
    /// The original's page.
    pub fuente: &'static str,
}

impl Foto {
    /// The note under its card: who made it and the license.
    pub fn credito(&self) -> String {
        format!("{} · {}", self.autor, self.licencia.texto())
    }
}

/// The gallery's folder, inside the data folder.
pub fn carpeta() -> PathBuf {
    chiaki_settings::app_paths::path_for("fondos-galeria")
}

/// The full picture, if it's already here. Only its size is looked at: the hash was checked
/// before it was saved, and the file is written whole or not at all.
pub fn bajada(f: &Foto) -> Option<PathBuf> {
    let r = carpeta().join(f.archivo);
    (std::fs::metadata(&r).ok()?.len() == f.bytes).then_some(r)
}

/// The pictures being downloaded right now (one download per picture).
static BAJANDO: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

/// Downloads `f` to the gallery's folder (blocking: call it off the UI thread).
pub fn bajar(f: &Foto) -> Result<PathBuf, String> {
    let url = format!("{URL_BASE}{}", f.archivo);
    let resp = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout(Duration::from_secs(120))
        .https_only(true)
        .build()
        .get(&url)
        .call()
        .map_err(|e| e.to_string())?;
    let mut datos = Vec::with_capacity(f.bytes as usize);
    resp.into_reader()
        .take(f.bytes + 1)
        .read_to_end(&mut datos)
        .map_err(|e| e.to_string())?;
    verificar(f, &datos)?;
    guardar(f, &datos)
}

/// Is `datos` the expected picture?
fn verificar(f: &Foto, datos: &[u8]) -> Result<(), String> {
    if datos.len() as u64 != f.bytes {
        return Err(format!("{} bytes, expected {}", datos.len(), f.bytes));
    }
    let hex: String = Sha256::digest(datos)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if hex != f.sha256 {
        return Err("not the expected picture (SHA-256)".into());
    }
    Ok(())
}

/// Writes the picture next to its final name and then renames it, so a half-written file never
/// looks like a downloaded one.
fn guardar(f: &Foto, datos: &[u8]) -> Result<PathBuf, String> {
    let dir = carpeta();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let destino = dir.join(f.archivo);
    let parcial = destino.with_extension("parcial");
    std::fs::write(&parcial, datos).map_err(|e| e.to_string())?;
    std::fs::rename(&parcial, &destino).map_err(|e| e.to_string())?;
    Ok(destino)
}

/// The pictures whose last download failed, and when (see [`ESPERA`]).
static FALLADAS: Mutex<Vec<(&'static str, Instant)>> = Mutex::new(Vec::new());

/// How long a failed picture waits before it's tried again on its own.
const ESPERA: Duration = Duration::from_secs(5 * 60);

/// Downloads `f` if it isn't here yet and isn't on its way, and redraws the windows when it
/// arrives (until then the background is its preview). A picture that failed less than
/// [`ESPERA`] ago is left alone unless `insistir` (the user chose it again). `None` when there's
/// nothing to do; the task gives the error, for whoever wants to tell the user.
pub fn asegurar(
    f: &'static Foto,
    insistir: bool,
    cx: &mut gpui::App,
) -> Option<gpui::Task<Result<(), String>>> {
    if bajada(f).is_some() {
        return None;
    }
    {
        let mut falladas = FALLADAS.lock().unwrap_or_else(PoisonError::into_inner);
        falladas.retain(|(a, cuando)| cuando.elapsed() < ESPERA && !(insistir && *a == f.archivo));
        if falladas.iter().any(|(a, _)| *a == f.archivo) {
            return None;
        }
        let mut bajando = BAJANDO.lock().unwrap_or_else(PoisonError::into_inner);
        if bajando.contains(&f.archivo) {
            return None;
        }
        bajando.push(f.archivo);
    }
    let tarea = cx.background_executor().spawn(async move { bajar(f) });
    Some(cx.spawn(async move |cx| {
        let r = tarea.await;
        BAJANDO
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|a| *a != f.archivo);
        match &r {
            Ok(_) => {
                tracing::info!("home background: {} downloaded", f.archivo);
                let _ = cx.update(|cx| cx.refresh_windows());
            }
            Err(e) => {
                tracing::warn!("home background: could not download {}: {e}", f.archivo);
                FALLADAS
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push((f.archivo, Instant::now()));
            }
        }
        r.map(|_| ())
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn foto(datos: &[u8]) -> Foto {
        Foto {
            archivo: "prueba-galeria.jpg",
            bytes: datos.len() as u64,
            sha256: "",
            autor: "Alguien",
            licencia: Licencia::Cc0,
            fuente: "https://example.org/",
        }
    }

    #[test]
    fn solo_se_acepta_la_imagen_esperada() {
        let datos = b"una imagen";
        let hex: String = Sha256::digest(datos)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let hex: &'static str = Box::leak(hex.into_boxed_str());
        let bien = Foto {
            sha256: hex,
            ..foto(datos)
        };
        assert!(verificar(&bien, datos).is_ok());
        assert!(
            verificar(&bien, b"una imagex").is_err(),
            "same size, other bytes"
        );
        assert!(verificar(&bien, b"corta").is_err());
        assert_eq!(bien.credito(), "Alguien · CC0");
    }
}
