// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: módulo nuevo de Axolot.
//! Fluidez con IA: la imagen intermedia la genera **AMD FSR Frame Generation 4** (Radeon RX 9000)
//! en vez de AMF FRC, con el flujo óptico propio de `chiaki-escalado` como vectores de
//! movimiento. Es un «motor» de la fluidez (F6, [`crate::interpolar`]): el ritmo, las repetidas,
//! los Hz que hacen falta, el vsync y el aviso si falla son los mismos.
//!
//! FSR FG 4 no viene en el driver: las DLL firmadas del SDK se bajan del GitHub oficial de AMD
//! (`chiaki_escalado::sdk`, commit y SHA-256 fijos) a la carpeta de datos de Axolot. Con una
//! Radeon RX 9000 se instalan solas al abrir el visor ([`instalar`], en otro hilo), y así F6
//! enciende la IA al instante ([`lista`]); en otras GPU no se baja nada. Preparar los shaders
//! (unos segundos la primera vez) también va en otro hilo; mientras, el video sigue sin
//! intermedias y el menú dice qué está haciendo.
//!
//! FSR FG se despacha **a mano** en una textura propia, sin su swapchain: el visor presenta con
//! su D3D11 de siempre, así que el menú, los avisos y las estadísticas nunca pasan por la
//! interpolación (se dibujan después, sobre la imagen o en su capa).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use chiaki_escalado::corte::{Detector, Huella};
use chiaki_escalado::ffx::Biblioteca;
use chiaki_escalado::{Interpolador, sdk};
use chiaki_i18n::t;
use windows::Win32::Graphics::Direct3D11::{ID3D11ShaderResourceView, ID3D11Texture2D};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

use crate::Fotograma;
use crate::formato::Sub;
use crate::pantalla::Gpu;

/// Dónde quedan las DLL del SDK de AMD (`AXOLOT_FSR_FG_DIR` la cambia, para las pruebas: se
/// comprueban igual).
pub fn carpeta() -> PathBuf {
    std::env::var_os("AXOLOT_FSR_FG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| chiaki_settings::app_paths::path_for("amd-fsr-fg"))
}

/// Lo que hace el hilo de preparación.
#[derive(Clone)]
enum Estado {
    /// Bajando las DLL de AMD (porcentaje).
    Bajando(u8),
    /// Cargando FSR FG y sus shaders.
    Preparando,
    Listo(&'static Biblioteca),
    /// Por qué no y el detalle técnico (para el registro).
    Fallo(Motivo, String),
}

/// Por qué la fluidez con IA no funciona.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motivo {
    /// La GPU no es una Radeon RX 9000 (sin FSR 4 en el driver).
    SinRx9000,
    /// No se pudieron bajar (o comprobar) las DLL de AMD.
    SinBajar,
    /// Falló al prepararse o al generar.
    Fallo,
}

impl Motivo {
    /// Aviso para quien usa el visor.
    pub fn largo(self) -> String {
        match self {
            Motivo::SinRx9000 => t!("capture.fluidez.ia_sin_rx9000"),
            Motivo::SinBajar => t!("capture.fluidez.ia_sin_bajar"),
            Motivo::Fallo => t!("capture.fluidez.ia_fallo"),
        }
        .to_owned()
    }

    /// Para el valor de la fila del menú.
    pub fn corto(self) -> String {
        match self {
            Motivo::SinRx9000 => t!("capture.fluidez.ia_corto_rx9000"),
            Motivo::SinBajar => t!("capture.fluidez.ia_corto_bajar"),
            Motivo::Fallo => t!("capture.fluidez.ia_corto_fallo"),
        }
        .to_owned()
    }
}

/// El motor con IA de la fluidez.
pub struct MotorIa {
    estado: Arc<Mutex<Estado>>,
    interpolador: Option<Interpolador>,
    detector: Detector,
    /// Extra: FSR FG rechazó varias intermedias por cuadro (×3 o más): solo una (×2).
    solo_una: bool,
}

/// Extra: una sola descarga a la vez en la carpeta de las DLL (la instalación al abrir el visor y
/// la de encender la IA pueden coincidir).
static DESCARGA: Mutex<()> = Mutex::new(());

/// Extra: esta GPU es una RX 9000 y las DLL de AMD ya están comprobadas: F6 puede encender la IA.
static LISTA: AtomicBool = AtomicBool::new(false);

/// Extra: si la fluidez con IA se puede encender ya (RX 9000 y DLL de AMD en su sitio). Lo deja
/// al día [`instalar`] (o la primera vez que se prepara la IA).
pub fn lista() -> bool {
    LISTA.load(Ordering::Relaxed)
}

/// Extra: ¿esta GPU tiene FSR 4 en el driver (RDNA 4, Radeon RX 9000)? Es lo mismo que pide
/// FSR FG 4.
fn es_rx9000(g: &Gpu) -> bool {
    chiaki_escalado::Escalador::nuevo(g.dispositivo(), chiaki_escalado::Preferencia::Fsr4)
        .is_ok_and(|e| e.hay_version())
}

/// Extra: al abrir el visor, en otro hilo: con una Radeon RX 9000 comprueba las DLL de FSR FG y,
/// si faltan, las baja del GitHub oficial de AMD (commit y SHA-256 fijos), para que F6 encienda
/// la IA sin esperar. Con otra GPU no baja nada. Si falla (sin conexión), F6 sigue con AMF FRC
/// y se vuelve a intentar al abrir el visor otra vez.
pub fn instalar() {
    if lista() {
        return;
    }
    let r = std::thread::Builder::new()
        .name("fsr-fg-instalar".into())
        .spawn(|| {
            let Ok(g) = Gpu::nueva() else { return };
            if !es_rx9000(&g) {
                tracing::debug!("capture: no RX 9000 (no FSR 4 in the driver): AI frame generation not installed");
                return;
            }
            drop(g);
            let dir = carpeta();
            let _una = DESCARGA.lock().unwrap_or_else(|p| p.into_inner());
            match sdk::verificar(&dir) {
                Ok(_) => LISTA.store(true, Ordering::Relaxed),
                Err(falta) => {
                    tracing::info!(
                        "capture: installing AMD FSR FG ({falta:?} in {}) from GitHub (commit {})",
                        dir.display(),
                        sdk::COMMIT
                    );
                    let t0 = std::time::Instant::now();
                    match sdk::descargar(&dir, &|_, _| {}) {
                        Ok(_) => {
                            tracing::info!("capture: AMD FSR FG installed in {:.1?}", t0.elapsed());
                            LISTA.store(true, Ordering::Relaxed);
                        }
                        Err(e) => tracing::warn!("capture: could not install AMD FSR FG: {e}"),
                    }
                }
            }
        });
    if let Err(e) = r {
        tracing::warn!("capture: could not start the AMD FSR FG install: {e}");
    }
}

fn poner(estado: &Mutex<Estado>, e: Estado) {
    *estado.lock().unwrap_or_else(|p| p.into_inner()) = e;
}

/// En otro hilo: mira que sea una Radeon RX 9000 (antes de bajar nada), comprueba (o baja) las
/// DLL, carga la API y crea un interpolador de usar y tirar en otro dispositivo para que el
/// driver deje los shaders en su caché y para saber ya si esta GPU tiene FSR FG 4.
fn preparar(estado: Arc<Mutex<Estado>>, tam: (u32, u32)) {
    let hilo = estado.clone();
    let r = std::thread::Builder::new()
        .name("fluidez-ia".into())
        .spawn(move || {
            let t0 = std::time::Instant::now();
            let g = match Gpu::nueva() {
                Ok(g) => g,
                Err(e) => {
                    return poner(&hilo, Estado::Fallo(Motivo::Fallo, e.to_string()));
                }
            };
            // FSR 4 en el driver = RDNA 4, lo mismo que pide FSR FG 4.
            if !es_rx9000(&g) {
                return poner(
                    &hilo,
                    Estado::Fallo(
                        Motivo::SinRx9000,
                        "the driver has no FSR 4 (RDNA 4) for this GPU".into(),
                    ),
                );
            }
            let dir = carpeta();
            let una = DESCARGA.lock().unwrap_or_else(|p| p.into_inner());
            let loader = match sdk::verificar(&dir) {
                Ok(l) => l,
                Err(falta) => {
                    tracing::info!("capture: AMD FSR FG DLLs {falta:?} in {}", dir.display());
                    poner(&hilo, Estado::Bajando(0));
                    let avance = |b: u64, total: u64| {
                        let p = (b * 100 / total.max(1)).min(99) as u8;
                        poner(&hilo, Estado::Bajando(p));
                    };
                    match sdk::descargar(&dir, &avance) {
                        Ok(l) => {
                            tracing::info!(
                                "capture: AMD FSR FG DLLs downloaded from GitHub (commit {})",
                                sdk::COMMIT
                            );
                            l
                        }
                        Err(e) => {
                            return poner(
                                &hilo,
                                Estado::Fallo(Motivo::SinBajar, e),
                            );
                        }
                    }
                }
            };
            drop(una);
            LISTA.store(true, Ordering::Relaxed);
            poner(&hilo, Estado::Preparando);
            let r = Biblioteca::de_ruta(&loader).and_then(|lib| {
                let mut it = Interpolador::nuevo(g.dispositivo(), lib)?;
                it.preparar(tam, DXGI_FORMAT_B8G8R8A8_UNORM)?;
                Ok((lib, it.version().unwrap_or("?").to_owned()))
            });
            match r {
                Ok((lib, version)) => {
                    tracing::info!(
                        "capture: AMD FSR Frame Generation {version} prepared in {:.1?}",
                        t0.elapsed()
                    );
                    poner(&hilo, Estado::Listo(lib));
                }
                Err(e) => {
                    let motivo = if e.contains("no FSR Frame Generation 4") {
                        Motivo::SinRx9000
                    } else {
                        Motivo::Fallo
                    };
                    poner(&hilo, Estado::Fallo(motivo, e));
                }
            }
        });
    if let Err(e) = r {
        poner(&estado, Estado::Fallo(Motivo::Fallo, e.to_string()));
    }
}

/// Lo que da [`MotorIa::procesar`].
pub enum Salida {
    /// Las intermedias entre el fotograma anterior y este, en orden (extra: una o varias).
    Intermedias(Vec<ID3D11ShaderResourceView>),
    /// Todavía no (bajando, preparando, primer fotograma o corte de escena).
    Nada,
    /// Falló: por qué y el detalle técnico. Se vuelve al video sin intermedias.
    Fallo(Motivo, String),
}

impl MotorIa {
    /// Empieza a prepararse en otro hilo para un video de `tam`.
    pub fn nuevo(tam: (u32, u32)) -> MotorIa {
        let estado = Arc::new(Mutex::new(Estado::Preparando));
        preparar(estado.clone(), tam);
        MotorIa {
            estado,
            interpolador: None,
            detector: Detector::default(),
            solo_una: false,
        }
    }

    fn estado(&self) -> Estado {
        self.estado
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// ¿Terminó de prepararse (bien o mal)?
    pub fn preparado(&self) -> bool {
        matches!(self.estado(), Estado::Listo(_) | Estado::Fallo(..))
    }

    /// Para la fila del menú mientras se prepara: «Bajando de AMD… 40 %», «Preparando…».
    pub fn progreso(&self) -> Option<String> {
        match self.estado() {
            Estado::Bajando(p) => Some(t!("capture.fluidez.ia_bajando", n = p)),
            Estado::Preparando => Some(t!("capture.fluidez.ia_preparando").to_owned()),
            _ => None,
        }
    }

    /// Versión de FSR FG en uso (para el registro y las estadísticas).
    pub fn version(&self) -> Option<&str> {
        self.interpolador.as_ref().and_then(Interpolador::version)
    }

    /// Extra: cuántas intermedias por cuadro puede dar (1 si FSR FG rechazó más).
    pub fn maximo(&self) -> usize {
        if self.solo_una {
            1
        } else {
            chiaki_escalado::generacion::MAXIMO_GENERADAS
        }
    }

    /// Fotograma distinto nuevo: `tex` es su imagen RGB (BGRA8, de [`Gpu::a_rgb`]), `f` el
    /// fotograma (para ver si hay un corte de escena), `reiniciar` si el ritmo se cortó,
    /// `delta_ms` el tiempo desde el anterior y `cuantas` las intermedias que se piden.
    pub fn procesar(
        &mut self,
        gpu: &Gpu,
        tex: &ID3D11Texture2D,
        f: &Fotograma,
        reiniciar: bool,
        delta_ms: f32,
        cuantas: usize,
    ) -> Salida {
        let (w, h) = (f.ancho as usize, f.alto as usize);
        let huella = match f.sub {
            Sub::Nv12 => Huella::de_luma(&f.datos, w, h, w, 1),
            _ => Huella::de_luma(&f.datos, w, h, w * 2, 2),
        };
        let corte = self.detector.es_corte(huella);
        let lib = match self.estado() {
            Estado::Listo(lib) => lib,
            Estado::Fallo(motivo, detalle) => return Salida::Fallo(motivo, detalle),
            _ => return Salida::Nada,
        };
        let tam = (f.ancho, f.alto);
        let mut nuevo = false;
        if self.interpolador.as_ref().and_then(Interpolador::tam) != Some(tam) {
            let t0 = std::time::Instant::now();
            let r = match self.interpolador.take() {
                Some(it) => Ok(it),
                None => Interpolador::nuevo(gpu.dispositivo(), lib),
            }
            .and_then(|mut it| {
                it.preparar(tam, DXGI_FORMAT_B8G8R8A8_UNORM)?;
                Ok(it)
            });
            match r {
                Ok(it) => {
                    tracing::info!(
                        "capture: AMD FSR FG {} ready for {}×{} in {:.0?}",
                        it.version().unwrap_or("?"),
                        tam.0,
                        tam.1,
                        t0.elapsed()
                    );
                    self.interpolador = Some(it);
                    nuevo = true;
                }
                Err(e) => {
                    return Salida::Fallo(Motivo::Fallo, e);
                }
            }
        }
        let cuantas = cuantas.clamp(1, self.maximo());
        let Some(it) = self.interpolador.as_mut() else {
            return Salida::Nada;
        };
        let Some(entrada) = it.textura_entrada() else {
            return Salida::Nada;
        };
        // SAFETY: las dos texturas son BGRA8 del mismo tamaño y del mismo dispositivo; la de
        // `a_rgb` ya no está enlazada como destino.
        unsafe { gpu.ctx.CopyResource(entrada, tex) };
        let reiniciar = reiniciar || corte || nuevo;
        let r = match it.procesar_varias(reiniciar, delta_ms, cuantas) {
            // Extra: si FSR FG no acepta varias por cuadro, se sigue con una (×2).
            Err(e) if cuantas > 1 => {
                tracing::warn!("capture: AMD FSR FG with {cuantas} frames per pair failed ({e}); using 1");
                self.solo_una = true;
                it.procesar_varias(true, delta_ms, 1).map(|_| Vec::new())
            }
            r => r,
        };
        match r {
            Ok(v) if !reiniciar && !v.is_empty() => Salida::Intermedias(v),
            Ok(_) => Salida::Nada,
            Err(e) => Salida::Fallo(Motivo::Fallo, e),
        }
    }

    /// Corte (sin señal, cambio de modo): lo siguiente no se interpola con lo anterior.
    pub fn reiniciar(&mut self) {
        self.detector.olvidar();
    }
}
