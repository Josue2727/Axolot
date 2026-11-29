//! Port von `gui/src/apppaths.cpp` + `gui/include/apppaths.h`.
//!
//! Die Anwendung ist portabel by default: alles (Settings, Profile,
//! PSN-Token, Logs, Caches) liegt in einem `data`-Ordner neben der exe.
//! Ist dieser Ort nicht beschreibbar (z.B. Installation unter
//! `Program Files`), wird transparent auf `%APPDATA%/Chiaki-Rs`
//! ausgewichen. Es wird nie in die Registry oder versteckte
//! Konfigurationsorte geschrieben.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// Basis-Override (für Tests und optionales App-Bootstrap-Flag);
/// wird in `base_path()` vor der automatischen Erkennung geprüft.
static BASE_OVERRIDE: Mutex<Option<PathBuf>> = Mutex::new(None);

static BASE_CACHE: OnceLock<PathBuf> = OnceLock::new();

/// C++ `dir_writable()`: erzeugt den Pfad (`mkpath`) und testet per
/// `.write_probe`-Datei, ob er wirklich beschreibbar ist.
fn dir_writable(path: &Path) -> bool {
    if std::fs::create_dir_all(path).is_err() {
        return false;
    }
    let probe = path.join(".write_probe");
    match std::fs::File::create(&probe) {
        Ok(_) => {
            // Datei schließt beim Drop; Danach entfernen.
            drop(std::fs::remove_file(&probe));
            true
        }
        Err(_) => false,
    }
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(|p| p.to_path_buf())
}

/// Fallback: `%APPDATA%/Axolot` (Windows). Entspricht dem
/// `QStandardPaths::AppDataLocation` der C++-App. Fehlt `APPDATA`, wird
/// das Arbeitsverzeichnis benutzt (wie im C++ `QDir::currentPath()`).
///
/// Axolot: antes era `%APPDATA%/Chiaki-Rs` (la de chiaki-rust). Si solo existe
/// esa, se copia la primera vez (sin tocar la original, que puede seguir usando
/// chiaki-rust) para no perder consolas registradas ni ajustes.
#[cfg(windows)]
fn fallback_app_data() -> PathBuf {
    match std::env::var("APPDATA") {
        Ok(dir) if !dir.is_empty() => {
            let base = PathBuf::from(dir);
            let nueva = base.join("Axolot");
            let vieja = base.join("Chiaki-Rs");
            if !nueva.exists() && vieja.is_dir() {
                if let Err(e) = copiar_carpeta(&vieja, &nueva) {
                    tracing::warn!("could not copy {} to {}: {e}", vieja.display(), nueva.display());
                }
            }
            nueva
        }
        _ => std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
    }
}

/// Linux y otros Unix: `$XDG_DATA_HOME/axolot` (normalmente `~/.local/share/axolot`), como
/// pide la especificación XDG Base Directory. En Flatpak, `XDG_DATA_HOME` ya apunta dentro de
/// `~/.var/app/<id>/`. Sin `HOME`, el directorio de trabajo (como en Windows sin `APPDATA`).
#[cfg(not(windows))]
fn fallback_app_data() -> PathBuf {
    xdg_data_home(
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from),
        std::env::var_os("HOME").map(PathBuf::from),
    )
    .map(|d| d.join("axolot"))
    .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

/// `XDG_DATA_HOME` si es una ruta absoluta (la especificación manda ignorar las relativas);
/// si no, `$HOME/.local/share`.
#[cfg(any(not(windows), test))]
fn xdg_data_home(xdg: Option<PathBuf>, home: Option<PathBuf>) -> Option<PathBuf> {
    xdg.filter(|p| p.is_absolute())
        .or_else(|| home.filter(|h| h.is_absolute()).map(|h| h.join(".local").join("share")))
}

/// ¿Se usa `data/` junto al ejecutable? En Windows, siempre que se pueda escribir (Axolot es
/// portable). En Linux el ejecutable suele estar en `/usr/bin`, `/app/bin` (Flatpak) o dentro de
/// una AppImage: ahí solo se usa si alguien ya creó esa carpeta a propósito (modo portable).
#[cfg(windows)]
fn usar_data_junto_al_exe(data_dir: &Path) -> bool {
    dir_writable(data_dir)
}

#[cfg(not(windows))]
fn usar_data_junto_al_exe(data_dir: &Path) -> bool {
    data_dir.is_dir() && dir_writable(data_dir)
}

/// Marca que dejan los instaladores de Axolot (`axolot-setup`) junto al exe cuando se instala
/// para todos los usuarios. Entonces `data/` junto al exe la compartirían todos (y en Archivos
/// de programa solo la puede escribir un administrador), así que cada usuario usa la suya.
pub const MARCA_TODOS: &str = "todos-los-usuarios.txt";

fn instalado_para_todos(exe_dir: &Path) -> bool {
    exe_dir.join(MARCA_TODOS).is_file()
}

/// Copia una carpeta entera (a una carpeta temporal y luego la renombra, para que un corte a
/// medias no deje una copia incompleta que parezca buena).
#[cfg_attr(not(windows), allow(dead_code))]
fn copiar_carpeta(desde: &Path, hasta: &Path) -> std::io::Result<()> {
    fn copiar(desde: &Path, hasta: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(hasta)?;
        for e in std::fs::read_dir(desde)? {
            let e = e?;
            let destino = hasta.join(e.file_name());
            if e.file_type()?.is_dir() {
                copiar(&e.path(), &destino)?;
            } else {
                std::fs::copy(e.path(), destino)?;
            }
        }
        Ok(())
    }
    let mut temporal = hasta.as_os_str().to_owned();
    temporal.push(".copiando");
    let temporal = PathBuf::from(temporal);
    let _ = std::fs::remove_dir_all(&temporal);
    copiar(desde, &temporal)?;
    std::fs::rename(&temporal, hasta)
}

/// Portabler Daten-Basispfad; `data/` neben der exe wenn beschreibbar,
/// sonst der AppData-Fallback. Das Ergebnis wird gecacht (wie das
/// `static const` im C++) — für Tests gibt es [`set_base_override`].
pub fn base_path() -> &'static Path {
    {
        let guard = BASE_OVERRIDE.lock().unwrap();
        if let Some(p) = guard.as_ref() {
            // Override nur beim ersten Zugriff in den Cache übernehmen
            return BASE_CACHE.get_or_init(|| p.clone());
        }
    }
    BASE_CACHE.get_or_init(|| match exe_dir() {
        Some(exe_dir) => base_para_exe(&exe_dir),
        None => {
            let app_data = fallback_app_data();
            let _ = std::fs::create_dir_all(&app_data);
            app_data
        }
    })
}

/// Extra: la carpeta de datos de un Axolot con el exe en `exe_dir` (la misma regla que
/// [`base_path`], sin la caché). La usa el instalador para dejar un ajuste.
pub fn base_para_exe(exe_dir: &Path) -> PathBuf {
    let data_dir = exe_dir.join("data");
    if !instalado_para_todos(exe_dir) && usar_data_junto_al_exe(&data_dir) {
        return data_dir;
    }
    let app_data = fallback_app_data();
    let _ = std::fs::create_dir_all(&app_data);
    app_data
}

/// True, wenn `base_path()` zum `data`-Ordner neben der exe aufgelöst hat.
pub fn is_portable() -> bool {
    match exe_dir() {
        Some(exe_dir) => exe_dir.join("data") == base_path(),
        None => false,
    }
}

/// Setzt den Basispfad für Tests/Bootstrap (überschreibt die Erkennung).
/// Muss vor dem ersten `base_path()`-Aufruf gesetzt werden.
pub fn set_base_override(path: Option<PathBuf>) {
    let mut guard = BASE_OVERRIDE.lock().unwrap();
    *guard = path;
}

/// Erzeugt den Daten-Basispfad, falls er nicht existiert.
pub fn ensure_data_dir() -> std::io::Result<&'static Path> {
    std::fs::create_dir_all(base_path())?;
    Ok(base_path())
}

/// `baseDir()/filename`.
pub fn path_for(filename: &str) -> PathBuf {
    base_path().join(filename)
}

/// Haupt-Settings-Datei, `settings.ini` im Basispfad. Nicht-leere
/// Profilnamen mappen auf `profiles/<sanitisierter Name>.ini`.
pub fn settings_file(profile: &str) -> PathBuf {
    settings_file_in(base_path(), profile)
}

/// Wie [`settings_file`], aber mit explizitem Basispfad (Tests, Tools).
pub fn settings_file_in(base: &Path, profile: &str) -> PathBuf {
    if profile.is_empty() {
        return base.join("settings.ini");
    }
    // Profilnamen für die Verwendung als Dateinamen absichern
    let mut safe = String::with_capacity(profile.len());
    for c in profile.chars() {
        if c.is_ascii_alphanumeric() || c == ' ' || c == '_' || c == '-' {
            safe.push(c);
        } else {
            safe.push('_');
        }
    }
    base.join("profiles").join(format!("{safe}.ini"))
}

/// libplacebo-Renderparameter-Speicher (QSettings-INI).
pub fn placebo_file() -> PathBuf {
    path_for("placebo_render_params.ini")
}

/// Verzeichnis für Session-Logs (`log` im Basispfad).
pub fn log_dir() -> PathBuf {
    let dir = path_for("log");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Verzeichnis für Caches wie den libplacebo-Shader-Cache.
pub fn cache_dir() -> PathBuf {
    let dir = path_for("cache");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writable_probe_matches_cxx_rules() {
        // schreibbarer Ordner → true
        let tmp = std::env::temp_dir().join(format!("chiaki-settings-ap-ok-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(dir_writable(&tmp));
        assert!(tmp.join("data").is_dir() == false);

        // Pfad unterhalb einer Datei → create_dir_all schlägt fehl → false
        let blocker = tmp.join("blocker");
        std::fs::write(&blocker, b"x").unwrap();
        assert!(!dir_writable(&blocker.join("data")));

        // Probe-Datei muss entfernt worden sein
        assert!(!tmp.join(".write_probe").exists());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn settings_file_profiles_sanitized() {
        // reine Pfadberechnung — nutzt die echte Basiserkennung
        assert_eq!(settings_file(""), base_path().join("settings.ini"));
        assert_eq!(
            settings_file("Profil 1-A"),
            base_path().join("profiles").join("Profil 1-A.ini")
        );
        assert_eq!(
            settings_file("a/b\\c:d?*e"),
            base_path().join("profiles").join("a_b_c_d__e.ini")
        );
        assert_eq!(placebo_file(), base_path().join("placebo_render_params.ini"));
        assert_eq!(path_for("foo/bar.ini"), base_path().join("foo/bar.ini"));
    }

    #[test]
    fn la_marca_de_todos_los_usuarios_se_ve() {
        let tmp = std::env::temp_dir().join(format!("axolot-marca-todos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        assert!(!instalado_para_todos(&tmp));
        // Una carpeta con ese nombre no cuenta: tiene que ser el archivo.
        std::fs::create_dir_all(tmp.join(MARCA_TODOS)).unwrap();
        assert!(!instalado_para_todos(&tmp));
        std::fs::remove_dir(tmp.join(MARCA_TODOS)).unwrap();
        std::fs::write(tmp.join(MARCA_TODOS), "x").unwrap();
        assert!(instalado_para_todos(&tmp));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn base_path_is_absolute() {
        assert!(base_path().is_absolute(), "base_path = {:?}", base_path());
    }

    #[test]
    fn carpeta_de_datos_xdg() {
        let abs = std::env::temp_dir();
        assert_eq!(
            xdg_data_home(Some(abs.join("xdg")), Some(abs.join("casa"))),
            Some(abs.join("xdg"))
        );
        // Una XDG_DATA_HOME relativa no vale: se usa HOME.
        assert_eq!(
            xdg_data_home(Some(PathBuf::from("rel")), Some(abs.join("casa"))),
            Some(abs.join("casa").join(".local").join("share"))
        );
        assert_eq!(xdg_data_home(None, Some(PathBuf::from("rel"))), None);
        assert_eq!(xdg_data_home(None, None), None);
    }

    #[test]
    fn copia_la_carpeta_vieja_entera() {
        let raiz = std::env::temp_dir().join(format!("axolot-copia-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raiz);
        let vieja = raiz.join("Chiaki-Rs");
        std::fs::create_dir_all(vieja.join("log")).unwrap();
        std::fs::write(vieja.join("settings.ini"), "[a]
b=1
").unwrap();
        std::fs::write(vieja.join("log").join("x.log"), "hola").unwrap();
        let nueva = raiz.join("Axolot");
        copiar_carpeta(&vieja, &nueva).unwrap();
        assert_eq!(std::fs::read_to_string(nueva.join("settings.ini")).unwrap(), "[a]
b=1
");
        assert_eq!(std::fs::read_to_string(nueva.join("log").join("x.log")).unwrap(), "hola");
        assert!(vieja.join("settings.ini").exists(), "la original no se toca");
        assert!(!raiz.join("Axolot.copiando").exists());
        let _ = std::fs::remove_dir_all(&raiz);
    }
}
