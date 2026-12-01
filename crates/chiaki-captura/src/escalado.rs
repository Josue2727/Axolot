// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: módulo nuevo de Axolot.
//! AMD FSR 4 en el visor de capturadora (F7 con una GPU que no es NVIDIA; apagado de entrada):
//! la capturadora da 1080p y, en una ventana o pantalla más grande, FSR 4 (el de IA, del driver
//! AMD) lo amplía en vez del escalado bilineal. Como el video no trae vectores de movimiento ni
//! profundidad, los calcula [`chiaki_escalado`] con un flujo óptico propio; en cada corte de
//! escena FSR olvida su historia.
//!
//! Solo FSR 4: sin el jitter de cámara de un juego, FSR 3.1 queda por debajo del bilineal
//! (medido; ver `docs/ESCALADO.md`). Sin GPU AMD RDNA 4 o si algo falla se apaga sola (y el menú
//! dice por qué); el video sigue por el camino normal. Remote Play no pasa por aquí.
//!
//! Extra: **Intel XeSS** como otro motor ([`Motor`], Ajustes → «Ampliación (F7)»): en
//! «Automático», el que amplía sin una RX 9000 (Intel Arc, Radeon anteriores). Su DLL oficial
//! (firmada por Intel) se baja del GitHub de Intel la primera vez que se enciende, en otro hilo;
//! mientras, el video sigue sin ampliar y el menú muestra el avance.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chiaki_escalado::corte::{Detector, Huella};
use chiaki_escalado::{Escalador, Preferencia, sdk, xess};
use chiaki_i18n::t;
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Device, ID3D11RenderTargetView, ID3D11ShaderResourceView,
};

use crate::Fotograma;

/// Cuánto tiene que durar un tamaño de ventana nuevo antes de rehacer FSR (crearlo tarda de 0,1
/// a 0,5 s: mientras se arrastra el borde, se ve como siempre).
const QUIETO: Duration = Duration::from_millis(300);
/// Por debajo de esto no se amplía: la ventana mide casi lo mismo que el video.
const MINIMO: f32 = 1.05;

/// Extra: quién amplía (Ajustes → «Ampliación (F7)»).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Motor {
    /// AMD FSR 4 si la GPU lo tiene (Radeon RX 9000); si no, Intel XeSS.
    #[default]
    Auto,
    Fsr4,
    Xess,
}

impl Motor {
    pub const TODOS: [Motor; 3] = [Motor::Auto, Motor::Fsr4, Motor::Xess];

    /// De la clave de Ajustes (`plus/visor_escalado`); otra cosa o vacía = automático.
    pub fn de_clave(s: &str) -> Motor {
        match s.trim() {
            "fsr4" => Motor::Fsr4,
            "xess" => Motor::Xess,
            _ => Motor::Auto,
        }
    }

    pub fn clave(self) -> &'static str {
        match self {
            Motor::Auto => "auto",
            Motor::Fsr4 => "fsr4",
            Motor::Xess => "xess",
        }
    }

    /// Para la lista de Ajustes (las marcas no se traducen).
    pub fn nombre(self) -> String {
        match self {
            // El mismo «Automático» del HDR de la capturadora.
            Motor::Auto => t!("captura_hdr.auto").to_owned(),
            Motor::Fsr4 => "AMD FSR 4".to_owned(),
            Motor::Xess => "Intel XeSS".to_owned(),
        }
    }
}

/// Extra: la descarga de XeSS (una por visor, en otro hilo).
#[derive(Clone)]
enum Descarga {
    Bajando(u8),
    Lista(&'static xess::Biblioteca),
    Fallo,
}

/// Extra: dónde quedan las DLL de XeSS: la carpeta de datos de Axolot (o `AXOLOT_XESS_DIR`).
fn carpeta_xess() -> std::path::PathBuf {
    std::env::var_os("AXOLOT_XESS_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| chiaki_settings::app_paths::path_for("intel-xess"))
}

/// Extra: comprueba (o baja) `libxess.dll` y la carga, en otro hilo.
fn empezar_descarga() -> Arc<Mutex<Descarga>> {
    let estado = Arc::new(Mutex::new(Descarga::Bajando(0)));
    let hilo = estado.clone();
    let poner = |e: &Mutex<Descarga>, d: Descarga| {
        *e.lock().unwrap_or_else(|p| p.into_inner()) = d;
    };
    let r = std::thread::Builder::new()
        .name("xess-bajar".into())
        .spawn(move || {
            let dir = carpeta_xess();
            let dll = match sdk::XESS.verificar(&dir) {
                Ok(d) => Ok(d),
                Err(falta) => {
                    tracing::info!(
                        "capture: Intel XeSS {falta:?} in {}: downloading from GitHub (commit {})",
                        dir.display(),
                        sdk::XESS_COMMIT
                    );
                    let t0 = Instant::now();
                    let r = sdk::XESS.descargar(&dir, &|b, total| {
                        let p = (b * 100 / total.max(1)).min(99) as u8;
                        poner(&hilo, Descarga::Bajando(p));
                    });
                    if r.is_ok() {
                        tracing::info!("capture: Intel XeSS downloaded in {:.1?}", t0.elapsed());
                    }
                    r
                }
            };
            match dll.and_then(|d| xess::Biblioteca::de_ruta(&d)) {
                Ok(lib) => {
                    tracing::info!("capture: Intel XeSS {} loaded", lib.version());
                    poner(&hilo, Descarga::Lista(lib));
                }
                Err(e) => {
                    tracing::warn!("capture: Intel XeSS unavailable: {e}");
                    poner(&hilo, Descarga::Fallo);
                }
            }
        });
    if let Err(e) = r {
        tracing::warn!("capture: could not start the Intel XeSS download: {e}");
        poner(&estado, Descarga::Fallo);
    }
    estado
}

/// Qué pasó con el último fotograma.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Estado {
    /// Nada pedido.
    #[default]
    Apagado,
    /// Pedido, pero la ventana no es más grande que el video (o se está por rehacer).
    EnEspera,
    /// El último fotograma salió por FSR.
    Activo,
    /// No está la DLL de FidelityFX del driver AMD (la GPU no es AMD o el driver es viejo).
    NoAmd,
    /// El driver no da FSR 4 (no es una Radeon RX 9000, RDNA 4).
    SinFsr4,
    /// Falló: apagado hasta reabrir el visor.
    Fallo,
    /// Extra: bajando Intel XeSS (porcentaje).
    Bajando(u8),
    /// Extra: no se pudo bajar (o cargar) Intel XeSS.
    SinXess,
}

impl Estado {
    /// No se puede usar hasta reabrir el visor o cambiar de motor.
    fn sin_arreglo(self) -> bool {
        matches!(self, Estado::NoAmd | Estado::SinFsr4 | Estado::Fallo | Estado::SinXess)
    }
}

/// FSR del visor (vive en el hilo de la ventana).
#[derive(Default)]
pub struct FsrVisor {
    /// Pedido (F7 o el menú).
    pub pedido: bool,
    /// Extra: el motor de Ajustes y el que quedó elegido (`Some(true)` = XeSS).
    motor: Motor,
    elegido: Option<bool>,
    xess: Option<Arc<Mutex<Descarga>>>,
    esc: Option<Escalador>,
    estado: Estado,
    /// Tamaño nuevo (video, salida) que espera a que la ventana se quede quieta.
    pendiente: Option<(Tamanos, Instant)>,
    detector: Detector,
    corte: bool,
    ultimo: Option<Instant>,
    /// Qué se procesó la última vez (fotograma, imagen de origen, tamaños) y lo que salió: si el
    /// visor vuelve a dibujar lo mismo (un aviso, el menú), no se pasa otra vez por FSR.
    hecho: Option<(Clave, ID3D11ShaderResourceView)>,
}

/// Lo que identifica un cuadro de entrada: fotograma subido, imagen de origen (la de la fluidez
/// o 0), tamaño del video y de la salida.
pub type Clave = (u64, usize, (u32, u32), (u32, u32));

/// Tamaño del video y de la salida.
type Tamanos = ((u32, u32), (u32, u32));

/// Tamaño par al que ampliar `video` para una caja de `caja` píxeles, o `None` si no amplía.
pub fn ampliar(video: (u32, u32), caja: (f32, f32)) -> Option<(u32, u32)> {
    let (vw, vh) = (video.0 as f32, video.1 as f32);
    if vw < 64.0 || vh < 64.0 {
        return None;
    }
    let s = (caja.0 / vw).min(caja.1 / vh);
    if s < MINIMO {
        return None;
    }
    let par = |v: f32| ((v / 2.0).round() as u32 * 2).max(2);
    Some((par(caja.0), par(caja.1)))
}

impl FsrVisor {
    /// Qué pasó con el último fotograma.
    pub fn estado(&self) -> Estado {
        self.estado
    }

    /// Nada pedido: suelta FSR (y su memoria de la GPU).
    pub fn apagar(&mut self) {
        self.esc = None;
        self.pendiente = None;
        self.hecho = None;
        self.detector.olvidar();
        if !self.estado.sin_arreglo() {
            self.estado = Estado::Apagado;
        }
    }

    /// Extra: el motor de Ajustes. Si cambia, se suelta el que había y se vuelve a elegir.
    pub fn poner_motor(&mut self, m: Motor) {
        if m == self.motor {
            return;
        }
        self.motor = m;
        self.elegido = None;
        self.esc = None;
        self.pendiente = None;
        self.hecho = None;
        self.estado = Estado::Apagado;
    }

    /// Extra: ¿amplía (o va a ampliar) con Intel XeSS? Para el nombre de la fila y los avisos.
    pub fn usa_xess(&self) -> bool {
        self.elegido.unwrap_or(self.motor == Motor::Xess)
    }

    /// Fotograma nuevo de la capturadora: ¿es un corte de escena? (Se mira la luma en la CPU, una
    /// muestra de cada pocas: no hace falta la GPU.)
    pub fn mirar(&mut self, f: &Fotograma) {
        if !self.pedido {
            return;
        }
        let (w, h) = (f.ancho as usize, f.alto as usize);
        // Extra: en 10 bits, el byte alto de cada palabra (la luma en 8 bits).
        let (desde, bytes) = f.sub.luma8();
        let datos = f.datos.get(desde..).unwrap_or_default();
        let h = Huella::de_luma(datos, w, h, f.sub.bytes_fila(w), bytes);
        if self.detector.es_corte(h) {
            self.corte = true;
        }
    }

    /// Carga FSR del driver (una vez): `false` si no hay (sin GPU AMD o sin FSR 4; queda en el
    /// estado). Se llama al encenderlo para que el aviso ya diga si se puede. Extra: con XeSS
    /// (elegido o automático sin FSR 4), `false` mientras se baja.
    pub fn cargar(&mut self, disp: &ID3D11Device) -> bool {
        if self.esc.is_some() {
            return true;
        }
        if self.estado.sin_arreglo() {
            return false;
        }
        let xess = match self.elegido {
            Some(x) => x,
            None => {
                let x = match self.motor {
                    Motor::Xess => true,
                    motor => match Escalador::nuevo(disp, Preferencia::Fsr4) {
                        Ok(e) if e.hay_version() => {
                            self.esc = Some(e);
                            false
                        }
                        r => {
                            let sin_amd = r.is_err();
                            let motivo = r.err().unwrap_or_else(|| {
                                "the AMD driver offers no FSR 4 on this GPU".to_owned()
                            });
                            if motor == Motor::Fsr4 {
                                tracing::info!("capture: FSR not available: {motivo}");
                                self.estado = if sin_amd {
                                    Estado::NoAmd
                                } else {
                                    Estado::SinFsr4
                                };
                                return false;
                            }
                            tracing::info!("capture: no FSR 4 ({motivo}): upscaling with Intel XeSS");
                            true
                        }
                    },
                };
                self.elegido = Some(x);
                if self.esc.is_some() {
                    return true;
                }
                x
            }
        };
        if !xess {
            // FSR 4 ya elegido (se soltó al apagarlo).
            return match Escalador::nuevo(disp, Preferencia::Fsr4) {
                Ok(e) => {
                    self.esc = Some(e);
                    true
                }
                Err(e) => {
                    tracing::info!("capture: FSR not available: {e}");
                    self.estado = Estado::NoAmd;
                    false
                }
            };
        }
        let descarga = self.xess.get_or_insert_with(empezar_descarga).clone();
        let d = descarga.lock().unwrap_or_else(|p| p.into_inner()).clone();
        match d {
            Descarga::Bajando(n) => {
                self.estado = Estado::Bajando(n);
                false
            }
            Descarga::Fallo => {
                self.estado = Estado::SinXess;
                false
            }
            Descarga::Lista(lib) => match Escalador::nuevo_xess(disp, lib) {
                Ok(e) => {
                    self.esc = Some(e);
                    true
                }
                Err(e) => {
                    tracing::warn!("capture: Intel XeSS off: {e}");
                    self.estado = Estado::Fallo;
                    false
                }
            },
        }
    }

    fn fallar(&mut self, e: String) -> Option<ID3D11RenderTargetView> {
        tracing::warn!("capture: FSR off: {e}");
        self.estado = Estado::Fallo;
        self.esc = None;
        self.hecho = None;
        None
    }

    /// Antes de dibujar: deja FSR listo para `video` → la caja de `caja` píxeles. Devuelve dónde
    /// dibujar el cuadro (RGB, `video` píxeles) si hay que pasarlo por FSR, o `None` para dibujar
    /// como siempre (no pedido, no hace falta, falló o se está por rehacer).
    pub fn preparar(
        &mut self,
        disp: &ID3D11Device,
        video: (u32, u32),
        caja: (f32, f32),
    ) -> Option<ID3D11RenderTargetView> {
        if !self.pedido {
            self.apagar();
            return None;
        }
        if self.estado.sin_arreglo() {
            return None;
        }
        let Some(salida) = ampliar(video, caja) else {
            self.estado = Estado::EnEspera;
            self.pendiente = None;
            return None;
        };
        if !self.cargar(disp) {
            return None;
        }
        let esc = self.esc.as_mut()?;
        let listo = esc.rtv_entrada().is_some()
            && self.hecho.as_ref().is_some_and(|(c, _)| c.2 == video && c.3 == salida);
        if !listo {
            // Tamaño nuevo: se rehace cuando la ventana deja de cambiar.
            let quieto = match self.pendiente {
                Some(((v, s), desde)) if v == video && s == salida => desde.elapsed() >= QUIETO,
                _ => {
                    self.pendiente = Some(((video, salida), Instant::now()));
                    // La primera vez (al encenderlo) no hace falta esperar.
                    esc.rtv_entrada().is_none() && self.hecho.is_none()
                }
            };
            if !quieto {
                self.estado = Estado::EnEspera;
                return None;
            }
            let t = Instant::now();
            if let Err(e) = esc.preparar(video, salida) {
                return self.fallar(e);
            }
            tracing::info!(
                "capture: FSR {} ready: {}x{} -> {}x{} in {} ms",
                esc.version().unwrap_or("?"),
                video.0,
                video.1,
                salida.0,
                salida.1,
                t.elapsed().as_millis()
            );
            self.pendiente = None;
            self.hecho = None;
            self.corte = true;
        }
        self.esc.as_ref()?.rtv_entrada().cloned()
    }

    /// ¿Ya se procesó este cuadro? Entonces, lo que salió (y su tamaño).
    pub fn ya_hecho(&self, clave: Clave) -> Option<(ID3D11ShaderResourceView, (u32, u32))> {
        self.hecho
            .as_ref()
            .filter(|(c, _)| *c == clave)
            .map(|(c, v)| (v.clone(), c.3))
    }

    /// Pasa por FSR lo que el visor dibujó en la entrada. Devuelve la salida y su tamaño.
    pub fn procesar(&mut self, clave: Clave) -> Option<(ID3D11ShaderResourceView, (u32, u32))> {
        let ahora = Instant::now();
        let delta = self
            .ultimo
            .map_or(16.7, |t| (ahora - t).as_secs_f32() * 1000.0)
            .clamp(1.0, 100.0);
        self.ultimo = Some(ahora);
        let reiniciar = std::mem::take(&mut self.corte);
        let r = self.esc.as_mut()?.procesar(reiniciar, delta);
        match r {
            Ok(v) => {
                self.estado = Estado::Activo;
                self.hecho = Some((clave, v.clone()));
                Some((v, clave.3))
            }
            Err(e) => {
                self.fallar(e);
                None
            }
        }
    }

    /// Versión de FSR en uso («4.1.2 *» = la del driver).
    pub fn version(&self) -> Option<&str> {
        self.esc.as_ref().and_then(Escalador::version)
    }

    /// Texto de la fila del menú.
    pub fn texto(&self) -> String {
        if !self.pedido {
            return t!("capture.fsr.apagado").to_owned();
        }
        match self.estado {
            Estado::NoAmd => t!("capture.fsr.no_amd").to_owned(),
            Estado::SinFsr4 => t!("capture.fsr.sin_fsr4").to_owned(),
            Estado::Fallo | Estado::SinXess => t!("capture.fsr.fallo_corto").to_owned(),
            Estado::Bajando(n) => t!("capture.fsr.xess_bajando", n = n),
            Estado::Activo => t!("capture.fsr.activo").to_owned(),
            _ => t!("capture.fsr.sin_ampliar").to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amplia_solo_si_la_caja_es_mas_grande() {
        assert_eq!(ampliar((1920, 1080), (1920.0, 1080.0)), None);
        assert_eq!(ampliar((1920, 1080), (1990.0, 1119.0)), None);
        assert_eq!(ampliar((1920, 1080), (2560.0, 1440.0)), Some((2560, 1440)));
        assert_eq!(ampliar((1920, 1080), (3839.0, 2159.4)), Some((3840, 2160)));
        assert_eq!(ampliar((32, 32), (3840.0, 2160.0)), None);
    }

    #[test]
    fn motor_de_ajustes() {
        for m in Motor::TODOS {
            assert_eq!(Motor::de_clave(m.clave()), m);
        }
        assert_eq!(Motor::de_clave(""), Motor::Auto);
        assert_eq!(Motor::de_clave("otro"), Motor::Auto);
        assert_eq!(Motor::Xess.nombre(), "Intel XeSS");
        let mut f = FsrVisor::default();
        assert!(!f.usa_xess());
        f.poner_motor(Motor::Xess);
        assert!(f.usa_xess());
        // Bajando no es un error: se sigue intentando; sin XeSS sí.
        assert!(!Estado::Bajando(10).sin_arreglo());
        assert!(Estado::SinXess.sin_arreglo());
        f.pedido = true;
        f.estado = Estado::Bajando(42);
        assert!(f.texto().contains("42"));
    }

    #[test]
    fn apagado_no_hace_nada() {
        let mut f = FsrVisor::default();
        assert_eq!(f.estado(), Estado::Apagado);
        f.mirar(&Fotograma::vacio());
        assert!(!f.corte, "sin pedirlo no mira los cuadros");
        f.apagar();
        assert_eq!(f.estado(), Estado::Apagado);
    }
}
