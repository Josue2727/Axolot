// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: módulo nuevo de Axolot.
//! Las DLL que Axolot no reparte y se bajan aparte ([`Paquete`]), siempre de un commit fijo del
//! repositorio oficial en GitHub y comprobando tamaño y SHA-256 antes de cargarlas (también cada
//! vez que se cargan: la carpeta es del usuario). Ver `docs/ESCALADO.md`.
//!
//! - [`FSR_FG`]: las DLL firmadas del **AMD FSR SDK v2.4.0** para la generación de cuadros con
//!   IA (FSR Frame Generation 4.0.2): el driver no la trae en su `amd_fidelityfx_dx12.dll`. Con
//!   una Radeon RX 9000 se bajan solas al abrir el visor.
//! - [`XESS`]: `libxess.dll` del **Intel XeSS SDK 3.0.2** (firmada por Intel) y su licencia, para
//!   escalar con XeSS. Se bajan al elegirlo.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

/// Commit de la etiqueta `v2.4.0` de `GPUOpen-LibrariesAndSDKs/FidelityFX-SDK`.
pub const COMMIT: &str = "7539ae8b6568ad29ed78a753404351daf3b5cca7";

/// Un archivo del SDK: nombre en la carpeta local, camino en el repositorio, tamaño y SHA-256
/// (medidos sobre los de ese commit; el blob de git coincide con el que da la API de GitHub).
pub struct Archivo {
    pub nombre: &'static str,
    pub camino: &'static str,
    pub tam: u64,
    pub sha256: &'static str,
}

/// El loader de la API y el efecto de generación de cuadros (firmados por AMD).
pub const ARCHIVOS: [Archivo; 2] = [
    Archivo {
        nombre: "amd_fidelityfx_loader_dx12.dll",
        camino: "amd_fidelityfx_loader_dx12.dll",
        tam: 39_184,
        sha256: "e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb",
    },
    Archivo {
        nombre: "amd_fidelityfx_framegeneration_dx12.dll",
        camino: "amd_fidelityfx_framegeneration_dx12.dll",
        tam: 29_679_376,
        sha256: "e6843252f58b0341a0d80f6a20bc0d840643ee95bc48c22cac08745344577bb6",
    },
];

/// Extra: un juego de archivos que se baja junto: de qué repositorio y commit, y cuáles.
pub struct Paquete {
    /// Para el registro.
    pub nombre: &'static str,
    /// Carpeta del commit fijo en raw.githubusercontent.com (termina en `/`).
    pub base: &'static str,
    /// El primero es el que se carga.
    pub archivos: &'static [Archivo],
}

/// La generación de cuadros de AMD (FSR FG 4).
pub const FSR_FG: Paquete = Paquete {
    nombre: "AMD FSR SDK 2.4.0",
    base: "https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/7539ae8b6568ad29ed78a753404351daf3b5cca7/Kits/FidelityFX/signedbin/",
    archivos: &ARCHIVOS,
};

/// Commit de la etiqueta `v3.0.2` de `intel/xess` (la DLL es la misma que en `main`).
pub const XESS_COMMIT: &str = "8fe81bdbbaf00b3c1b733fd0d830c333dc84e6f0";

/// Extra: Intel XeSS Super Resolution: la DLL firmada por Intel y su licencia (que pide ir junto a
/// la DLL).
pub const XESS: Paquete = Paquete {
    nombre: "Intel XeSS SDK 3.0.2",
    base: "https://raw.githubusercontent.com/intel/xess/8fe81bdbbaf00b3c1b733fd0d830c333dc84e6f0/",
    archivos: &[
        Archivo {
            nombre: "libxess.dll",
            camino: "bin/libxess.dll",
            tam: 77_795_704,
            sha256: "251659dd84a3e84de67c886a4186e01f3eca49b00641906fe38bb6b807e5d5b7",
        },
        Archivo {
            nombre: "LICENSE-xess.txt",
            camino: "LICENSE.txt",
            tam: 4_194,
            sha256: "784be42c39a4a4d03cf85d88e15e59d75828fca773ce45b8dbfffbd7eaf208df",
        },
    ],
};

/// Dónde está cada archivo de la generación de cuadros en GitHub.
pub fn url(nombre: &str) -> String {
    format!("{}{nombre}", FSR_FG.base)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// SHA-256 de un archivo (en hexadecimal).
fn huella(ruta: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(ruta)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

/// Por qué no se pueden usar las DLL de `carpeta`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Falta {
    /// No están (hay que bajarlas).
    NoEstan,
    /// Están pero no son las esperadas (otra versión o dañadas).
    Distintas(String),
}

/// Comprueba las DLL de la generación de cuadros en `carpeta` y devuelve la ruta del loader.
pub fn verificar(carpeta: &Path) -> Result<PathBuf, Falta> {
    FSR_FG.verificar(carpeta)
}

/// Baja las DLL de la generación de cuadros que falten (ver [`Paquete::descargar`]).
pub fn descargar(carpeta: &Path, avance: &dyn Fn(u64, u64)) -> Result<PathBuf, String> {
    FSR_FG.descargar(carpeta, avance)
}

impl Paquete {
    /// Dónde está el archivo `a` en GitHub.
    pub fn url(&self, a: &Archivo) -> String {
        format!("{}{}", self.base, a.camino)
    }

    /// Bytes de todo el paquete.
    pub fn total(&self) -> u64 {
        self.archivos.iter().map(|a| a.tam).sum()
    }

    /// Comprueba los archivos de `carpeta` y devuelve la ruta del primero (el que se carga).
    pub fn verificar(&self, carpeta: &Path) -> Result<PathBuf, Falta> {
        for a in self.archivos {
            let ruta = carpeta.join(a.nombre);
            let Ok(meta) = std::fs::metadata(&ruta) else {
                return Err(Falta::NoEstan);
            };
            if meta.len() != a.tam {
                return Err(Falta::Distintas(format!("{}: {} bytes", a.nombre, meta.len())));
            }
            match huella(&ruta) {
                Ok(h) if h == a.sha256 => {}
                Ok(h) => return Err(Falta::Distintas(format!("{}: SHA-256 {h}", a.nombre))),
                Err(e) => return Err(Falta::Distintas(format!("{}: {e}", a.nombre))),
            }
        }
        Ok(carpeta.join(self.archivos[0].nombre))
    }

    /// Baja los archivos que falten (o no coincidan) a `carpeta`, del commit fijo del repositorio
    /// oficial, y comprueba cada uno antes de dejarlo con su nombre. `avance(bajado, total)` se
    /// llama mientras baja. Bloquea: llamar en un hilo de fondo.
    pub fn descargar(&self, carpeta: &Path, avance: &dyn Fn(u64, u64)) -> Result<PathBuf, String> {
        std::fs::create_dir_all(carpeta).map_err(|e| format!("{}: {e}", carpeta.display()))?;
        let total = self.total();
        let agente = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(10))
            .user_agent("Axolot")
            .https_only(true)
            .build();
        let mut hecho = 0u64;
        for a in self.archivos {
            let ruta = carpeta.join(a.nombre);
            if huella(&ruta).is_ok_and(|h| h == a.sha256) {
                hecho += a.tam;
                continue;
            }
            let parcial = carpeta.join(format!("{}.parcial", a.nombre));
            let r = (|| -> Result<(), String> {
                let resp = agente
                    .get(&self.url(a))
                    .timeout(Duration::from_secs(10 * 60))
                    .call()
                    .map_err(|e| e.to_string())?;
                let mut lector = resp.into_reader().take(a.tam + 1);
                let mut archivo = std::fs::File::create(&parcial).map_err(|e| e.to_string())?;
                let mut h = Sha256::new();
                let mut bajado = 0u64;
                let mut buf = vec![0u8; 256 * 1024];
                loop {
                    let n = lector.read(&mut buf).map_err(|e| e.to_string())?;
                    if n == 0 {
                        break;
                    }
                    bajado += n as u64;
                    if bajado > a.tam {
                        return Err(format!("{}: too big", a.nombre));
                    }
                    h.update(&buf[..n]);
                    archivo.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                    avance(hecho + bajado, total);
                }
                archivo.sync_all().map_err(|e| e.to_string())?;
                let hh = hex(&h.finalize());
                if bajado != a.tam || hh != a.sha256 {
                    return Err(format!("{}: {bajado} bytes, SHA-256 {hh}", a.nombre));
                }
                Ok(())
            })();
            if let Err(e) = r {
                let _ = std::fs::remove_file(&parcial);
                return Err(e);
            }
            std::fs::rename(&parcial, &ruta).map_err(|e| format!("{}: {e}", ruta.display()))?;
            hecho += a.tam;
        }
        self.verificar(carpeta).map_err(|f| format!("{f:?}"))
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn huellas_de_xess() {
        assert!(XESS.base.contains(XESS_COMMIT));
        assert!(FSR_FG.base.contains(COMMIT));
        for a in XESS.archivos {
            assert_eq!(a.sha256.len(), 64);
            assert!(a.sha256.bytes().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
            assert!(XESS.url(a).starts_with("https://raw.githubusercontent.com/intel/xess/"));
            assert!(XESS.url(a).ends_with(a.camino));
        }
        assert_eq!(XESS.archivos[0].nombre, "libxess.dll");
    }

    /// La descarga de verdad de XeSS, del GitHub de Intel a una carpeta temporal (~78 MB; se
    /// borra al terminar). `cargo test -p chiaki-escalado baja_xess -- --ignored`.
    #[test]
    #[ignore]
    fn baja_xess_de_github() {
        let dir = std::env::temp_dir().join(format!("axolot-xess-bajar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let r = XESS.descargar(&dir, &|_, t| assert_eq!(t, XESS.total()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(r.expect("descarga").ends_with("libxess.dll"));
    }

    #[test]
    fn huellas_y_urls() {
        for a in &ARCHIVOS {
            assert_eq!(a.sha256.len(), 64);
            assert!(a.sha256.bytes().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
            assert!(url(a.nombre).starts_with(
                "https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/"
            ));
            assert!(url(a.nombre).ends_with(a.nombre));
        }
    }

    #[test]
    fn carpeta_vacia_o_con_otra_dll() {
        let dir = std::env::temp_dir().join(format!("axolot-fsr-fg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(verificar(&dir), Err(Falta::NoEstan));
        std::fs::create_dir_all(&dir).unwrap();
        for a in &ARCHIVOS {
            std::fs::write(dir.join(a.nombre), b"no es la DLL").unwrap();
        }
        assert!(matches!(verificar(&dir), Err(Falta::Distintas(_))));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// La descarga de verdad, del GitHub de AMD a una carpeta temporal (~30 MB; se borra al
    /// terminar). `cargo test -p chiaki-escalado baja_de_github -- --ignored`.
    #[test]
    #[ignore]
    fn baja_de_github() {
        let dir = std::env::temp_dir().join(format!("axolot-fsr-fg-bajar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let maximo = std::cell::Cell::new(0u64);
        let total: u64 = ARCHIVOS.iter().map(|a| a.tam).sum();
        let r = descargar(&dir, &|b, t| {
            assert_eq!(t, total);
            maximo.set(maximo.get().max(b));
        });
        let sin_parciales = std::fs::read_dir(&dir)
            .map(|d| d.flatten().all(|e| !e.file_name().to_string_lossy().ends_with(".parcial")))
            .unwrap_or(true);
        let _ = std::fs::remove_dir_all(&dir);
        let loader = r.expect("descarga");
        assert!(loader.ends_with(ARCHIVOS[0].nombre));
        assert_eq!(maximo.get(), total);
        assert!(sin_parciales);
    }

    /// Las DLL bajadas de verdad (si se pasan con `AXOLOT_FSR_FG_DIR`).
    #[test]
    fn las_de_amd_si_estan() {
        let Some(dir) = std::env::var_os("AXOLOT_FSR_FG_DIR") else {
            return;
        };
        let loader = verificar(Path::new(&dir)).expect("DLL del SDK");
        assert!(loader.ends_with(ARCHIVOS[0].nombre));
    }
}
