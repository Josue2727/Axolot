// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Extras sobre chiaki-rust (rama de Josue):
//!
//! - [`importar`]: pasa la consola registrada, los tokens PSN y los ajustes de PS-WRAP
//!   (registro `HKCU\Software\PS-WRAP`) a `settings.ini`, sin volver a registrar.
//! - [`grabacion`]: mientras hay stream, OBS graba siempre la partida y mantiene el búfer de
//!   clips (F9 = últimos 30 s), con versión vertical automática ([`vertical`]).
//! - [`presencia`]: Discord Rich Presence con el juego que corre en la PS5.
//! - [`rendimiento`]: núcleos de rendimiento, sin EcoQoS y resolución de temporizador.
//!
//! Comentarios en español (los del resto del repo siguen en alemán).

pub mod calidad;
pub mod carpetas;
pub mod catalogo;
// Extra: sonido, carpeta, nombre y antigüedad de los clips.
pub mod clips;
// Extra: videos con el codificador de la GPU en uso (NVENC o AMF).
pub mod codificador;
pub mod comprimir;
pub mod consola;
pub mod discord;
pub mod grabacion;
pub mod importar;
// Extra: equivalentes de Linux de lo que en Windows sale de la API del sistema.
#[cfg(not(windows))]
mod linux;
pub mod marcas;
pub mod momentos;
pub mod obs;
pub mod obs_ws;
pub mod presencia;
// Linux: /proc en vez de ToolHelp y ventanas (ver el archivo).
#[cfg_attr(not(windows), path = "linux/proceso.rs")]
pub mod proceso;
pub mod reacciones;
pub mod recorte;
pub mod rendimiento;
pub mod resumen;
pub mod retencion;
pub mod subtitulos;
pub mod vertical;

/// Carpeta de datos de la app (`data\` junto al exe en modo portable).
pub fn carpeta_datos() -> std::path::PathBuf {
    chiaki_settings::app_paths::base_path().to_path_buf()
}

/// Pruebas: una ruta escrita al estilo de Windows (`D:\v\x.mp4`) en la plataforma en la que
/// corren. En Linux queda `/D/v/x.mp4`: absoluta y con las mismas carpetas.
#[cfg(test)]
pub(crate) fn ruta(windows: &str) -> std::path::PathBuf {
    if cfg!(windows) {
        windows.into()
    } else {
        format!("/{}", windows.replace(':', "").replace('\\', "/")).into()
    }
}
