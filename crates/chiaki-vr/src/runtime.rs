//! ¿Hay un runtime de OpenXR? Lo mismo que mira el loader de Khronos, sin cargar nada:
//!
//! - la variable `XR_RUNTIME_JSON`, si está;
//! - Windows: `HKLM\SOFTWARE\Khronos\OpenXR\1` › `ActiveRuntime` (la pone SteamVR, Meta, WMR,
//!   Virtual Desktop… al elegirlo como runtime de OpenXR);
//! - Linux: `$XDG_CONFIG_HOME/openxr/1/active_runtime.json` (o `~/.config/…`), cada carpeta de
//!   `$XDG_CONFIG_DIRS` (o `/etc/xdg`) y `/etc/openxr/1/active_runtime.json`.
//!
//! El manifiesto es un JSON con `runtime.library_path` (relativo a la carpeta del manifiesto si
//! no es absoluto) y, a veces, `runtime.name`.

use std::path::{Path, PathBuf};

/// Un runtime de OpenXR listo para cargar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Runtime {
    /// El nombre que da su manifiesto («SteamVR», «Oculus»…), o el del archivo.
    pub nombre: String,
    pub manifiesto: PathBuf,
    pub biblioteca: PathBuf,
}

/// Lo que se encontró.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Deteccion {
    Listo(Runtime),
    /// No hay ningún runtime elegido.
    SinRuntime,
    /// Hay uno elegido pero no sirve (el motivo, en inglés, para el log).
    Roto(String),
}

/// Mira qué runtime está elegido en este equipo.
pub fn detectar() -> Deteccion {
    let env = std::env::var_os("XR_RUNTIME_JSON").map(PathBuf::from);
    let candidatos: Vec<PathBuf> = match env {
        Some(p) => vec![p],
        None => candidatos_del_sistema(),
    };
    detectar_en(&candidatos)
}

/// El primer manifiesto que existe de `candidatos`, leído.
pub fn detectar_en(candidatos: &[PathBuf]) -> Deteccion {
    let Some(manifiesto) = candidatos.iter().find(|p| p.is_file()) else {
        return Deteccion::SinRuntime;
    };
    let texto = match std::fs::read_to_string(manifiesto) {
        Ok(t) => t,
        Err(e) => return Deteccion::Roto(format!("cannot read the runtime manifest: {e}")),
    };
    match leer_manifiesto(&texto, manifiesto) {
        Ok(r) if r.biblioteca.is_file() => Deteccion::Listo(r),
        Ok(_) => Deteccion::Roto("the runtime library named by the manifest does not exist".into()),
        Err(e) => Deteccion::Roto(e),
    }
}

/// Lee un manifiesto de runtime (`manifiesto`: dónde está, para las rutas relativas).
pub fn leer_manifiesto(texto: &str, manifiesto: &Path) -> Result<Runtime, String> {
    let json: serde_json::Value =
        serde_json::from_str(texto).map_err(|e| format!("invalid runtime manifest: {e}"))?;
    let runtime = json.get("runtime").ok_or("runtime manifest without \"runtime\"")?;
    let ruta = runtime
        .get("library_path")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .ok_or("runtime manifest without \"library_path\"")?;
    let ruta = PathBuf::from(ruta);
    let biblioteca = if ruta.is_absolute() {
        ruta
    } else {
        manifiesto.parent().unwrap_or(Path::new(".")).join(ruta)
    };
    let nombre = runtime
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| manifiesto.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "OpenXR".to_owned());
    Ok(Runtime { nombre, manifiesto: manifiesto.to_path_buf(), biblioteca })
}

#[cfg(windows)]
fn candidatos_del_sistema() -> Vec<PathBuf> {
    registro_activo().into_iter().collect()
}

/// `HKLM\SOFTWARE\Khronos\OpenXR\1` › `ActiveRuntime` (vista de 64 bits).
#[cfg(windows)]
fn registro_activo() -> Option<PathBuf> {
    use windows::core::w;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let mut buf = vec![0u16; 1024];
    let mut bytes = (buf.len() * 2) as u32;
    // SAFETY: búfer propio y su tamaño en bytes; RegGetValueW lo termina en NUL.
    let r = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Khronos\\OpenXR\\1"),
            w!("ActiveRuntime"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if r.is_err() {
        return None;
    }
    let largo = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let s = String::from_utf16_lossy(&buf[..largo]);
    (!s.trim().is_empty()).then(|| PathBuf::from(s.trim()))
}

#[cfg(not(windows))]
fn candidatos_del_sistema() -> Vec<PathBuf> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    candidatos_linux(
        var("XDG_CONFIG_HOME"),
        var("HOME"),
        std::env::var("XDG_CONFIG_DIRS").ok().filter(|v| !v.is_empty()),
    )
}

/// Dónde busca el loader en Linux, en orden.
#[cfg_attr(windows, allow(dead_code))]
fn candidatos_linux(
    config_home: Option<PathBuf>,
    home: Option<PathBuf>,
    config_dirs: Option<String>,
) -> Vec<PathBuf> {
    const ARCHIVO: &str = "openxr/1/active_runtime.json";
    let mut v = Vec::new();
    if let Some(c) = config_home.or_else(|| home.map(|h| h.join(".config"))) {
        v.push(c.join(ARCHIVO));
    }
    let dirs = config_dirs.unwrap_or_else(|| "/etc/xdg".to_owned());
    v.extend(dirs.split(':').filter(|d| !d.is_empty()).map(|d| Path::new(d).join(ARCHIVO)));
    v.push(Path::new("/etc").join(ARCHIVO));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_manifiesto_da_nombre_y_biblioteca() {
        let m = Path::new("/opt/steamvr/openxr/steamxr_linux64.json");
        let r = leer_manifiesto(
            r#"{"file_format_version":"1.0.0","runtime":{"name":"SteamVR","library_path":"bin/vrclient.so"}}"#,
            m,
        )
        .unwrap();
        assert_eq!(r.nombre, "SteamVR");
        assert_eq!(r.biblioteca, Path::new("/opt/steamvr/openxr/bin/vrclient.so"));
        // Sin nombre: el del archivo. Con ruta absoluta: tal cual.
        let abs = if cfg!(windows) { "C:\\\\xr\\\\rt.dll" } else { "/xr/rt.so" };
        let r = leer_manifiesto(&format!(r#"{{"runtime":{{"library_path":"{abs}"}}}}"#), m).unwrap();
        assert_eq!(r.nombre, "steamxr_linux64");
        assert_eq!(r.biblioteca, PathBuf::from(abs.replace("\\\\", "\\")));
        for roto in ["", "{}", r#"{"runtime":{}}"#, r#"{"runtime":{"library_path":"  "}}"#] {
            assert!(leer_manifiesto(roto, m).is_err(), "{roto}");
        }
    }

    #[test]
    fn detecta_el_primero_que_existe() {
        let dir = std::env::temp_dir().join(format!("axolot-vr-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bib = dir.join("runtime.bin");
        std::fs::write(&bib, b"x").unwrap();
        let bueno = dir.join("bueno.json");
        std::fs::write(&bueno, r#"{"runtime":{"name":"Prueba","library_path":"runtime.bin"}}"#).unwrap();
        let sin_bib = dir.join("sin_bib.json");
        std::fs::write(&sin_bib, r#"{"runtime":{"library_path":"no-existe.bin"}}"#).unwrap();
        let falta = dir.join("falta.json");

        assert_eq!(detectar_en(&[]), Deteccion::SinRuntime);
        assert_eq!(detectar_en(std::slice::from_ref(&falta)), Deteccion::SinRuntime);
        match detectar_en(&[falta.clone(), bueno.clone()]) {
            Deteccion::Listo(r) => {
                assert_eq!(r.nombre, "Prueba");
                assert_eq!(r.biblioteca, bib);
            }
            otro => panic!("{otro:?}"),
        }
        assert!(matches!(detectar_en(&[sin_bib]), Deteccion::Roto(_)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn en_linux_busca_donde_el_loader() {
        let v = candidatos_linux(None, Some("/home/a".into()), None);
        assert_eq!(
            v,
            [
                PathBuf::from("/home/a/.config/openxr/1/active_runtime.json"),
                PathBuf::from("/etc/xdg/openxr/1/active_runtime.json"),
                PathBuf::from("/etc/openxr/1/active_runtime.json"),
            ]
        );
        let v = candidatos_linux(Some("/c".into()), None, Some("/x:/y".into()));
        assert_eq!(v.len(), 4);
        assert_eq!(v[2], PathBuf::from("/y/openxr/1/active_runtime.json"));
    }
}
