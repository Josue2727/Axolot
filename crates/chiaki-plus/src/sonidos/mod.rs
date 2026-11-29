// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Reconoce qué suena en el micrófono (risa, grito, voz normal…) en esta PC, para los momentos
//! automáticos. Usa YAMNet (Google, Apache-2.0; 521 clases de AudioSet) con un motor propio en
//! Rust: el espectrograma de [`espectro`], la red de [`red`] y los pesos leídos del `.onnx` con
//! [`onnx`]. En una CPU de escritorio tarda unos milisegundos por cada medio segundo de audio,
//! así que no hace falta GPU ni NPU.
//!
//! El modelo (7,5 MB, pesos en float16) no viene con la app: se baja una vez, al activar los
//! momentos automáticos, del repositorio de @audio/neural-tag en Hugging Face (`audiojs/yamnet`,
//! Apache-2.0), fijado a una revisión y comprobado con su SHA-256. Se guarda en `modelos\`.
//! El audio no sale de la PC.

pub mod espectro;
pub mod onnx;
pub mod red;
pub mod remuestreo;

use std::collections::VecDeque;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sha2::{Digest as _, Sha256};

use espectro::{Espectro, BANDAS, SALTO, VENTANA};
use red::{Red, CUADROS};

/// Nombre del archivo del modelo en `modelos\`.
pub const ARCHIVO: &str = "yamnet.fp16.onnx";
const URL: &str = "https://huggingface.co/audiojs/yamnet/resolve/\
32997c946aaca3ebca95148c657838b28fe0d794/yamnet.fp16.onnx";
const SHA256: &str = "0a1f3b050ebfdfa651e78fb12714c3c1fe750ceebd58529818a1ddddec515688";
const TAM: u64 = 7_495_175;

/// Cuadros entre dos parches (0,48 s).
const SALTO_PARCHE: usize = 48;

/// Clases de AudioSet que se usan (índices de `yamnet_class_map.csv`).
pub mod clase {
    /// «Speech».
    pub const VOZ: usize = 0;
    /// «Laughter», «Giggle», «Snicker», «Belly laugh», «Chuckle, chortle».
    pub const RISAS: [usize; 5] = [13, 15, 16, 17, 18];
    /// «Shout», «Bellow», «Whoop», «Yell», «Screaming», «Cheering».
    pub const GRITOS: [usize; 6] = [6, 7, 8, 9, 11, 61];
}

/// La red lista para usar.
pub struct Modelo {
    red: Red,
    espectro: Espectro,
}

impl Modelo {
    pub fn desde_bytes(b: &[u8]) -> Result<Modelo, String> {
        let pesos = onnx::pesos(b)?;
        Ok(Modelo {
            red: Red::desde_pesos(&pesos)?,
            espectro: Espectro::nuevo(),
        })
    }

    pub fn cargar(ruta: &Path) -> Result<Modelo, String> {
        let b = std::fs::read(ruta).map_err(|e| format!("{}: {e}", ruta.display()))?;
        Self::desde_bytes(&b)
    }

    /// Las 521 probabilidades de un parche log-mel (96 cuadros × 64 bandas).
    pub fn puntajes(&self, parche: &[f32]) -> Vec<f32> {
        self.red.puntajes(parche)
    }
}

/// Escucha continua: recibe audio a 16 kHz y, cada 0,48 s (en cuanto hay 0,96 s), clasifica
/// lo último.
pub struct Oido {
    modelo: Arc<Modelo>,
    pendiente: Vec<f32>,
    cuadros: VecDeque<[f32; BANDAS]>,
    /// Energía media (muestra²) de los [`SALTO`] nuevos de cada cuadro, para el nivel.
    energias: VecDeque<f64>,
    desde_ultimo: usize,
    parche: Vec<f32>,
}

impl Oido {
    pub fn nuevo(modelo: Arc<Modelo>) -> Self {
        Oido {
            modelo,
            pendiente: Vec::new(),
            cuadros: VecDeque::with_capacity(CUADROS + 1),
            energias: VecDeque::with_capacity(CUADROS + 1),
            desde_ultimo: 0,
            parche: vec![0.0; CUADROS * BANDAS],
        }
    }

    /// Agrega `muestras` (16 kHz, mono) y llama a `al_parche(puntajes, nivel_db)` por cada
    /// parche nuevo. `nivel_db` es el nivel (dBFS) de esos 0,96 s.
    pub fn oir(&mut self, muestras: &[f32], mut al_parche: impl FnMut(&[f32], f32)) {
        self.pendiente.extend_from_slice(muestras);
        let mut usado = 0;
        while usado + VENTANA <= self.pendiente.len() {
            let mut c = [0f32; BANDAS];
            self.modelo
                .espectro
                .cuadro(&self.pendiente[usado..usado + VENTANA], &mut c);
            let nuevos = &self.pendiente[usado + VENTANA - SALTO..usado + VENTANA];
            let e = nuevos.iter().map(|&m| f64::from(m) * f64::from(m)).sum::<f64>()
                / SALTO as f64;
            if self.cuadros.len() == CUADROS {
                self.cuadros.pop_front();
                self.energias.pop_front();
            }
            self.cuadros.push_back(c);
            self.energias.push_back(e);
            self.desde_ultimo += 1;
            usado += SALTO;
            if self.cuadros.len() == CUADROS && self.desde_ultimo >= SALTO_PARCHE {
                self.desde_ultimo = 0;
                for (d, c) in self.parche.as_chunks_mut::<BANDAS>().0.iter_mut().zip(&self.cuadros) {
                    *d = *c;
                }
                let p = self.modelo.puntajes(&self.parche);
                let e = self.energias.iter().sum::<f64>() / self.energias.len() as f64;
                let nivel = if e > 0.0 { (10.0 * e.log10()) as f32 } else { -90.0 };
                al_parche(&p, nivel.max(-90.0));
            }
        }
        self.pendiente.drain(..usado);
    }
}

/// Dónde está (o va) el modelo. `AXOLOT_YAMNET` lo cambia (pruebas).
pub fn ruta() -> PathBuf {
    if let Some(r) = std::env::var_os("AXOLOT_YAMNET") {
        return PathBuf::from(r);
    }
    chiaki_settings::app_paths::base_path()
        .join("modelos")
        .join(ARCHIVO)
}

/// En qué está el modelo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Estado {
    /// En el disco.
    Listo,
    /// No está y no se está bajando.
    Falta,
    Bajando,
    /// La última descarga falló (se reintenta al pedirlo otra vez).
    Error(String),
}

static ESTADO: Mutex<Option<Estado>> = Mutex::new(None);

/// En qué está el modelo (barato: se puede llamar en cada cuadro).
pub fn estado() -> Estado {
    let mut e = ESTADO.lock().unwrap_or_else(|p| p.into_inner());
    match &*e {
        Some(Estado::Bajando) => Estado::Bajando,
        Some(Estado::Listo) => Estado::Listo,
        otro => {
            if ruta().is_file() {
                *e = Some(Estado::Listo);
                Estado::Listo
            } else {
                otro.clone().unwrap_or(Estado::Falta)
            }
        }
    }
}

/// Si el modelo no está, lo baja en segundo plano (una sola descarga a la vez).
pub fn preparar() {
    {
        let mut e = ESTADO.lock().unwrap_or_else(|p| p.into_inner());
        if matches!(*e, Some(Estado::Bajando) | Some(Estado::Listo)) {
            return;
        }
        if ruta().is_file() {
            *e = Some(Estado::Listo);
            return;
        }
        *e = Some(Estado::Bajando);
    }
    let r = std::thread::Builder::new()
        .name("plus-modelo-sonidos".into())
        .spawn(|| {
            let destino = ruta();
            let r = descargar(&destino);
            let mut e = ESTADO.lock().unwrap_or_else(|p| p.into_inner());
            *e = Some(match r {
                Ok(()) => {
                    tracing::info!("sounds: model downloaded");
                    Estado::Listo
                }
                Err(err) => {
                    tracing::warn!("sounds: could not download the model: {err}");
                    Estado::Error(err)
                }
            });
        });
    if let Err(e) = r {
        *ESTADO.lock().unwrap_or_else(|p| p.into_inner()) = Some(Estado::Error(e.to_string()));
    }
}

fn descargar(destino: &Path) -> Result<(), String> {
    let dir = destino.parent().ok_or("no folder for the model")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let parcial = destino.with_extension("parcial");
    let resp = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout(Duration::from_secs(10 * 60))
        .https_only(true)
        .build()
        .get(URL)
        .call()
        .map_err(|e| e.to_string())?;
    let mut lector = resp.into_reader().take(TAM + 1);
    let mut datos = Vec::with_capacity(TAM as usize);
    lector.read_to_end(&mut datos).map_err(|e| e.to_string())?;
    verificar(&datos)?;
    let mut f = std::fs::File::create(&parcial).map_err(|e| e.to_string())?;
    f.write_all(&datos).map_err(|e| e.to_string())?;
    f.sync_all().map_err(|e| e.to_string())?;
    drop(f);
    // Que se pueda cargar antes de darlo por bueno.
    Modelo::desde_bytes(&datos)?;
    std::fs::rename(&parcial, destino).map_err(|e| e.to_string())
}

/// ¿Son los bytes del modelo esperado?
fn verificar(datos: &[u8]) -> Result<(), String> {
    if datos.len() as u64 != TAM {
        return Err(format!("{} bytes, expected {TAM}", datos.len()));
    }
    let h = Sha256::digest(datos);
    let hex: String = h.iter().map(|b| format!("{b:02x}")).collect();
    if hex != SHA256 {
        return Err("the file is not the expected model (SHA-256)".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_archivo_que_no_es_el_modelo_se_rechaza() {
        assert!(verificar(b"hola").is_err());
        assert!(verificar(&vec![0u8; TAM as usize]).is_err());
    }

    /// Baja el modelo de Hugging Face a una carpeta temporal y lo carga. Usa la red. `--ignored`.
    #[test]
    #[ignore]
    fn baja_el_modelo_de_verdad() {
        let dir = std::env::temp_dir().join(format!("sonidos-{}", std::process::id()));
        let destino = dir.join(ARCHIVO);
        descargar(&destino).expect("descarga");
        assert!(Modelo::cargar(&destino).is_ok());
        assert!(!destino.with_extension("parcial").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Con el modelo de verdad (`AXOLOT_YAMNET`): la voz es voz y el silencio no es risa.
    #[test]
    #[ignore]
    fn con_el_modelo_de_verdad() {
        let m = Arc::new(Modelo::cargar(&ruta()).expect("AXOLOT_YAMNET"));
        let mut oido = Oido::nuevo(m);
        let mut n = 0;
        oido.oir(&vec![0.0; 16_000 * 2], |p, nivel| {
            n += 1;
            assert!(nivel <= -89.0);
            assert!(clase::RISAS.iter().all(|&i| p[i] < 0.1));
        });
        assert!(n >= 2, "{n} parches en 2 s");
    }
}
