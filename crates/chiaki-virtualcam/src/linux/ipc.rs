// SPDX-License-Identifier: AGPL-3.0-only
// Extra: Axolot en Linux.
//! IPC entre la GUI y el proceso de la cámara virtual sin ventana, en Linux. Misma API que en
//! Windows, con archivos en la carpeta de datos en vez de objetos con nombre:
//!
//! * **Instancia**: `chiaki-virtualcam.lock` con un bloqueo exclusivo (`flock`) mientras el
//!   proceso vive. El sistema lo suelta solo si el proceso muere, como el mutex de Windows.
//! * **Parar**: la GUI crea `chiaki-virtualcam.stop`; el proceso lo ve en [`StopEvent::wait`],
//!   lo borra y termina.
//! * **PID**: `chiaki-virtualcam.pid`, solo para mostrarlo en la UI.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn ruta(nombre: &str) -> PathBuf {
    chiaki_settings::app_paths::base_path().join(nombre)
}

fn ruta_bloqueo() -> PathBuf {
    ruta("chiaki-virtualcam.lock")
}

fn ruta_parar() -> PathBuf {
    ruta("chiaki-virtualcam.stop")
}

/// Standard-Pfad der PID-Datei (`<data>/chiaki-virtualcam.pid`).
pub fn default_pid_path() -> PathBuf {
    ruta("chiaki-virtualcam.pid")
}

/// ¿Hay una instancia sin ventana corriendo? (Alguien tiene el bloqueo.)
pub fn is_running() -> bool {
    let Ok(f) = File::open(ruta_bloqueo()) else {
        return false;
    };
    matches!(f.try_lock_shared(), Err(TryLockError::WouldBlock))
}

/// PID aus der PID-Datei (nur Anzeige; keine Liveness-Aussage).
pub fn running_pid(pid_path: &Path) -> Option<u32> {
    let raw = std::fs::read_to_string(pid_path).ok()?;
    raw.trim().parse::<u32>().ok()
}

/// Pide a la instancia que termine. `false` si no hay ninguna.
pub fn request_stop() -> bool {
    is_running() && std::fs::write(ruta_parar(), b"").is_ok()
}

/// Bloqueo de instancia y archivo PID del proceso sin ventana. Al soltarlo se borra el PID y
/// se libera el bloqueo.
pub struct InstanceGuard {
    _bloqueo: File,
    pid_path: PathBuf,
}

impl InstanceGuard {
    pub fn acquire(pid_path: PathBuf) -> Result<Self, String> {
        let ruta = ruta_bloqueo();
        if let Some(dir) = ruta.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let bloqueo = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&ruta)
            .map_err(|e| format!("cannot open the instance lock ({}): {e}", ruta.display()))?;
        match bloqueo.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                return Err("a headless virtual camera instance is already running".to_string());
            }
            Err(TryLockError::Error(e)) => {
                return Err(format!("cannot lock the instance file: {e}"));
            }
        }
        if let Some(dir) = pid_path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(err) = std::fs::write(&pid_path, std::process::id().to_string()) {
            return Err(format!(
                "cannot write the PID file ({}): {err}",
                pid_path.display()
            ));
        }
        Ok(InstanceGuard {
            _bloqueo: bloqueo,
            pid_path,
        })
    }
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.pid_path);
    }
}

/// Aviso de «parar» para el proceso sin ventana.
pub struct StopEvent {
    ruta: PathBuf,
}

impl StopEvent {
    pub fn create() -> Result<Self, String> {
        let ruta = ruta_parar();
        // Un aviso viejo (de una instancia que murió antes de verlo) no cuenta.
        let _ = std::fs::remove_file(&ruta);
        Ok(StopEvent { ruta })
    }

    /// `true` = hay que parar, `false` = se acabó el tiempo.
    pub fn wait(&self, timeout_ms: u32) -> bool {
        let fin = Instant::now() + Duration::from_millis(u64::from(timeout_ms));
        loop {
            if self.ruta.exists() {
                let _ = std::fs::remove_file(&self.ruta);
                return true;
            }
            let ahora = Instant::now();
            if ahora >= fin {
                return false;
            }
            std::thread::sleep((fin - ahora).min(Duration::from_millis(50)));
        }
    }
}

impl Drop for StopEvent {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.ruta);
    }
}
