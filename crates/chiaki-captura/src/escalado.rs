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

use std::time::{Duration, Instant};

use chiaki_escalado::corte::{Detector, Huella};
use chiaki_escalado::{Escalador, Preferencia};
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
}

/// FSR del visor (vive en el hilo de la ventana).
#[derive(Default)]
pub struct FsrVisor {
    /// Pedido (F7 o el menú).
    pub pedido: bool,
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
        if !matches!(self.estado, Estado::NoAmd | Estado::SinFsr4 | Estado::Fallo) {
            self.estado = Estado::Apagado;
        }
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
    /// estado). Se llama al encenderlo para que el aviso ya diga si se puede.
    pub fn cargar(&mut self, disp: &ID3D11Device) -> bool {
        if self.esc.is_some() {
            return true;
        }
        if matches!(self.estado, Estado::NoAmd | Estado::SinFsr4 | Estado::Fallo) {
            return false;
        }
        match Escalador::nuevo(disp, Preferencia::Fsr4) {
            Ok(e) if e.hay_version() => {
                self.esc = Some(e);
                true
            }
            Ok(_) => {
                tracing::info!("capture: FSR: the AMD driver offers no FSR 4 on this GPU");
                self.estado = Estado::SinFsr4;
                false
            }
            Err(e) => {
                tracing::info!("capture: FSR not available: {e}");
                self.estado = Estado::NoAmd;
                false
            }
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
        if matches!(self.estado, Estado::NoAmd | Estado::SinFsr4 | Estado::Fallo) {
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
            Estado::Fallo => t!("capture.fsr.fallo_corto").to_owned(),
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
    fn apagado_no_hace_nada() {
        let mut f = FsrVisor::default();
        assert_eq!(f.estado(), Estado::Apagado);
        f.mirar(&Fotograma::vacio());
        assert!(!f.corte, "sin pedirlo no mira los cuadros");
        f.apagar();
        assert_eq!(f.estado(), Estado::Apagado);
    }
}
