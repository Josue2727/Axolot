//! Extensiones de Axolot: paquetes con temas de color, fondos de Inicio y las traducciones de
//! sus propios textos (fase 1) y, desde la fase 2, código: un componente de WebAssembly
//! (`extension.wasm`) que se comprueba aquí ([`codigo`]) y corre en `chiaki-extensiones-codigo`. El diseño está en `docs/EXTENSIONES.md`; la guía para
//! quien las hace, en `docs/EXTENSIONES-GUIA.md` (en inglés, `docs/EXTENSIONS-GUIDE.md`).
//!
//! El flujo:
//!
//! 1. [`paquete::analizar`] lee el archivo entero en memoria y lo comprueba todo (el ZIP, las
//!    rutas, los tipos, los tamaños, el manifiesto, los temas, las imágenes y los idiomas) sin
//!    escribir nada.
//! 2. La app muestra el diálogo de capacidades con lo que dice el [`paquete::Paquete`].
//! 3. [`instalar::instalar`] escribe esos mismos bytes (el archivo no se vuelve a leer) en una
//!    carpeta temporal y la renombra al final.
//! 4. [`registro::cargar`] lee las instaladas y registra los temas de las activas en
//!    `chiaki_settings::temas`; los fondos los toma `chiaki-ui` de [`registro::cargadas`].
//!
//! Nada de esto toca los ajustes de la app ni sus secretos: las extensiones viven en su propia
//! carpeta (`<datos>/extensiones`), con su propio `estado.toml` para las desactivadas.

pub mod ajustes;
pub mod codigo;
pub mod instalar;
pub mod manifiesto;
pub mod marca;
pub mod paquete;
pub mod registro;
pub mod textos;
pub mod zip;

use std::sync::atomic::{AtomicBool, Ordering};

pub use instalar::{carpeta, desinstalar, fijar_activa, instalar, Origen, Plan};
pub use manifiesto::{Capacidad, Incompatible, Manifiesto};
pub use paquete::{analizar, Paquete, Problema};
pub use registro::{cargadas, cargar, Cargadas, CodigoInstalado, Estado, FondoDeExtension, Instalada};

static MODO_SEGURO: AtomicBool = AtomicBool::new(false);

/// Modo seguro: arrancar sin cargar ninguna extensión (con `--sin-extensiones` o
/// `--no-extensions`, ver [`marca::OPCIONES_MODO_SEGURO`]). Las instaladas se listan igual, para
/// poder quitarlas, pero no se carga nada de ellas.
pub fn fijar_modo_seguro(si: bool) {
    MODO_SEGURO.store(si, Ordering::Relaxed);
}

pub fn modo_seguro() -> bool {
    MODO_SEGURO.load(Ordering::Relaxed)
}

/// Quita de `args` las opciones del modo seguro y dice si estaba alguna (para llamarlo antes de
/// leer el resto de la línea de comandos).
pub fn quitar_opcion_modo_seguro(args: &mut Vec<String>) -> bool {
    let antes = args.len();
    args.retain(|a| !marca::OPCIONES_MODO_SEGURO.contains(&a.as_str()));
    args.len() != antes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opcion_del_modo_seguro() {
        let mut args: Vec<String> = ["axolot", "--sin-extensiones", "--profile", "x"]
            .map(String::from)
            .into();
        assert!(quitar_opcion_modo_seguro(&mut args));
        assert_eq!(args, ["axolot", "--profile", "x"]);
        assert!(!quitar_opcion_modo_seguro(&mut args));
        let mut args: Vec<String> = ["axolot", "--no-extensions"].map(String::from).into();
        assert!(quitar_opcion_modo_seguro(&mut args));
    }

    /// Este crate no lee ni escribe los ajustes de la app ni sus secretos: de `chiaki_settings`
    /// solo usa la carpeta de datos (`app_paths::path_for`) y los temas, y ninguno de sus
    /// archivos nombra lo que guarda ajustes o secretos (las pruebas quedan fuera de la búsqueda).
    #[test]
    fn no_toca_los_secretos() {
        // Partes de nombres (en minúsculas).
        let prohibidos = [
            "settings.ini",
            "settings_file",
            "secretos",
            "inistore",
            "lista_ini",
            "hosts",
            "dpapi",
            "keyring",
            "rp_key",
            "regist_key",
            "token",
            "xbox",
            "psn",
            "password",
        ];
        // Palabras enteras.
        let palabras = ["pin", "obs", "settings", "credential"];
        let permitidos = ["chiaki_settings::app_paths::path_for", "chiaki_settings::temas"];
        let fuentes = [
            ("lib.rs", include_str!("lib.rs")),
            ("ajustes.rs", include_str!("ajustes.rs")),
            ("codigo.rs", include_str!("codigo.rs")),
            ("instalar.rs", include_str!("instalar.rs")),
            ("manifiesto.rs", include_str!("manifiesto.rs")),
            ("marca.rs", include_str!("marca.rs")),
            ("paquete.rs", include_str!("paquete.rs")),
            ("registro.rs", include_str!("registro.rs")),
            ("textos.rs", include_str!("textos.rs")),
            ("zip.rs", include_str!("zip.rs")),
        ];
        let mut usos = 0;
        for (archivo, fuente) in fuentes {
            // Solo el código, sin las pruebas.
            let codigo = fuente.split("#[cfg(test)]").next().unwrap_or(fuente);
            for linea in codigo.lines() {
                let l = linea.trim_start();
                if l.starts_with("//") {
                    continue;
                }
                let minus = l.to_ascii_lowercase();
                for p in prohibidos {
                    assert!(!minus.contains(p), "{archivo}: `{p}` en «{linea}»");
                }
                // `chiaki_settings` solo para lo permitido.
                for (i, _) in minus.match_indices("chiaki_settings") {
                    let resto = &l[i..];
                    assert!(
                        permitidos.iter().any(|p| resto.starts_with(p)),
                        "{archivo}: «{linea}»"
                    );
                    usos += 1;
                }
                let sin_crate = minus.replace("chiaki_settings", "");
                for w in sin_crate.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
                    assert!(!palabras.contains(&w), "{archivo}: `{w}` en «{linea}»");
                }
            }
        }
        assert!(usos > 0);
    }
}
