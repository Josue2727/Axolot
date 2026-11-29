// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: módulo nuevo de Axolot.
//! RTX Video (driver NVIDIA) en el visor de capturadora:
//!
//! - **Superresolución (F7)**: la capturadora da 1080p; en una ventana o pantalla más grande
//!   (1440p, 4K) el driver lo amplía con IA en vez de un escalado normal.
//! - **HDR (F8)**: en un monitor con el HDR de Windows encendido, convierte la imagen SDR de la
//!   capturadora en HDR10. La swapchain pasa a HDR10 solo mientras tanto
//!   ([`crate::pantalla::Pantalla`]).
//!
//! Entra la imagen RGB que el visor ya convirtió con la matriz y el rango elegidos (F2), la de la
//! fluidez si está encendida, y sale otra del tamaño en que se va a ver. Sin NVIDIA o si algo
//! falla se apaga sola (y el menú dice por qué); el video sigue por el camino normal.

use std::time::{Duration, Instant};

use chiaki_i18n::t;
use chiaki_nvidia::rtx::{self as nv, Color, Config, Formato, RtxVideo, Soporte};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Device, ID3D11ShaderResourceView, ID3D11Texture2D,
};
use windows::core::Interface;

/// Cuánto tiene que durar un tamaño de ventana nuevo antes de rehacer el procesador.
const QUIETO: Duration = Duration::from_millis(300);
/// Por debajo de esto no se amplía: la ventana mide casi lo mismo que el video.
const MINIMO: f32 = 1.05;

/// Qué pasó con el último fotograma.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Estado {
    /// Nada pedido.
    #[default]
    Apagada,
    /// Pedida, pero no hace falta (la ventana no es más grande o el monitor no está en HDR).
    EnEspera,
    /// El último fotograma salió por RTX Video.
    Activa {
        /// Con superresolución.
        vsr: bool,
        /// En HDR10.
        hdr: bool,
    },
    /// La GPU en uso no es NVIDIA (o el driver no tiene RTX Video).
    NoNvidia,
    /// Falló: apagada hasta reabrir el visor.
    Fallo,
}

struct Activo {
    rtx: RtxVideo,
    srv: ID3D11ShaderResourceView,
    cfg: Config,
}

/// RTX Video del visor (vive en el hilo de la ventana).
#[derive(Default)]
pub struct RtxVisor {
    /// Superresolución pedida (F7).
    pub vsr: bool,
    /// HDR pedido (F8).
    pub hdr: bool,
    soporte: Option<Option<Soporte>>,
    activo: Option<Activo>,
    pendiente: Option<(Config, Instant)>,
    estado: Estado,
    sin_hdr: bool,
}

/// Tamaño par al que ampliar `video` para una caja de `caja` píxeles, o `None` si no amplía.
pub fn ampliar(video: (u32, u32), caja: (f32, f32)) -> Option<(u32, u32)> {
    let (vw, vh) = (video.0 as f32, video.1 as f32);
    if vw < 16.0 || vh < 16.0 {
        return None;
    }
    let s = (caja.0 / vw).min(caja.1 / vh);
    if s < MINIMO {
        return None;
    }
    let par = |v: f32| ((v / 2.0).round() as u32 * 2).max(2);
    Some((par(caja.0), par(caja.1)))
}

impl RtxVisor {
    /// Qué pasó con el último fotograma.
    pub fn estado(&self) -> Estado {
        self.estado
    }

    /// Nada pedido: suelta el procesador.
    pub fn apagar(&mut self) {
        self.activo = None;
        self.pendiente = None;
        if !matches!(self.estado, Estado::NoNvidia | Estado::Fallo) {
            self.estado = Estado::Apagada;
        }
    }

    /// ¿Hay que pedirle HDR10 a la swapchain? (pedido, sin fallos y con un driver que lo tenga).
    pub fn quiere_hdr(&self) -> bool {
        self.hdr
            && !self.sin_hdr
            && self.estado != Estado::Fallo
            && self.soporte.is_none_or(|s| s.is_some_and(|s| s.hdr))
    }

    /// La swapchain no pudo pasar a HDR10: seguir sin HDR hasta reabrir el visor.
    pub fn sin_hdr(&mut self) {
        tracing::warn!("capture: RTX Video HDR off: the window does not support HDR10");
        self.sin_hdr = true;
        if self.activo.as_ref().is_some_and(|a| a.cfg.hdr) {
            self.activo = None;
        }
    }

    /// Procesa la imagen RGB `entrada` (de `video` píxeles, BGRA con `D3D11_BIND_RENDER_TARGET`)
    /// para verla en `caja` píxeles. `hdr_salida`: la swapchain está en HDR10. Devuelve lo que hay
    /// que dibujar, su tamaño y si es HDR10; `None` = dibujar como siempre.
    pub fn procesar(
        &mut self,
        disp: &ID3D11Device,
        entrada: &ID3D11Texture2D,
        video: (u32, u32),
        caja: (f32, f32),
        hdr_salida: bool,
    ) -> Option<(ID3D11ShaderResourceView, (u32, u32), bool)> {
        if !self.vsr && !self.hdr {
            self.apagar();
            return None;
        }
        if matches!(self.estado, Estado::NoNvidia | Estado::Fallo) {
            return None;
        }
        let soporte = *self.soporte.get_or_insert_with(|| {
            // SAFETY: dispositivo vivo del visor, en su hilo.
            match unsafe { nv::soporte(disp.as_raw()) } {
                // Extra: solo NVIDIA. La superresolución de Intel de una integrada no actúa con
                // video de más de 960×540, y las capturadoras dan 720p o 1080p.
                Ok(s) if s.fabricante == nv::Fabricante::Nvidia && (s.superresolucion || s.hdr) => {
                    tracing::info!("capture: RTX Video available: {s:?}");
                    Some(s)
                }
                Ok(_) => None,
                Err(e) => {
                    tracing::info!("capture: RTX Video unavailable: {e}");
                    None
                }
            }
        });
        let Some(soporte) = soporte else {
            self.estado = Estado::NoNvidia;
            return None;
        };
        let amplia = if self.vsr && soporte.superresolucion {
            ampliar(video, caja)
        } else {
            None
        };
        let hdr = self.hdr && soporte.hdr && hdr_salida && !self.sin_hdr;
        if amplia.is_none() && !hdr {
            self.estado = Estado::EnEspera;
            self.pendiente = None;
            return None;
        }
        let cfg = Config {
            entrada: video,
            salida: amplia.unwrap_or(video),
            formato: Formato::Bgra,
            color: Color::Bt709Limitado,
            superresolucion: amplia.is_some(),
            hdr,
        };
        let actual = self.activo.as_ref().map(|a| a.cfg);
        if actual == Some(cfg) {
            self.pendiente = None;
        } else {
            let ahora = Instant::now();
            let solo_ventana = actual.is_some_and(|a| {
                Config {
                    salida: cfg.salida,
                    ..a
                } == cfg
            });
            let estable = match self.pendiente {
                Some((p, desde)) if p == cfg => ahora.duration_since(desde) >= QUIETO,
                _ => {
                    self.pendiente = Some((cfg, ahora));
                    false
                }
            };
            if !solo_ventana || estable {
                self.pendiente = None;
                self.activo = None;
                match crear(disp, cfg) {
                    Ok(a) => {
                        tracing::info!(
                            "capture: RTX Video {}×{} → {}×{} (super resolution: {}, HDR: {})",
                            cfg.entrada.0,
                            cfg.entrada.1,
                            cfg.salida.0,
                            cfg.salida.1,
                            cfg.superresolucion,
                            cfg.hdr
                        );
                        self.activo = Some(a);
                    }
                    Err(e) => return self.fallar(e),
                }
            }
        }
        let a = self.activo.as_mut()?;
        // SAFETY: BGRA del mismo dispositivo, del tamaño de la configuración, con RENDER_TARGET.
        if let Err(e) = unsafe { a.rtx.procesar(entrada.as_raw(), 0) } {
            return self.fallar(format!("VideoProcessorBlt: {e}"));
        }
        self.estado = Estado::Activa {
            vsr: a.rtx.superresolucion(),
            hdr: a.cfg.hdr,
        };
        Some((a.srv.clone(), a.cfg.salida, a.cfg.hdr))
    }

    fn fallar(&mut self, motivo: String) -> Option<(ID3D11ShaderResourceView, (u32, u32), bool)> {
        tracing::warn!("capture: RTX Video off: {motivo}");
        self.estado = Estado::Fallo;
        self.activo = None;
        self.pendiente = None;
        None
    }

    /// Texto de la fila del menú de la superresolución (F7).
    pub fn texto_vsr(&self) -> String {
        if !self.vsr {
            return t!("capture.rtx.apagada").to_owned();
        }
        match self.estado {
            Estado::NoNvidia => t!("capture.rtx.no_nvidia").to_owned(),
            Estado::Fallo => t!("capture.rtx.fallo_corto").to_owned(),
            Estado::Activa { vsr: true, .. } => t!("capture.rtx.activa").to_owned(),
            _ => t!("capture.rtx.sin_ampliar").to_owned(),
        }
    }

    /// Texto de la fila del menú del HDR (F8).
    pub fn texto_hdr(&self, monitor_hdr: bool) -> String {
        if !self.hdr {
            return t!("capture.rtx.apagada").to_owned();
        }
        match self.estado {
            Estado::NoNvidia => t!("capture.rtx.no_nvidia").to_owned(),
            Estado::Fallo => t!("capture.rtx.fallo_corto").to_owned(),
            Estado::Activa { hdr: true, .. } => t!("capture.rtx.activa").to_owned(),
            _ if self.sin_hdr || !monitor_hdr => t!("capture.rtx.monitor_sdr").to_owned(),
            _ => t!("capture.rtx.activa").to_owned(),
        }
    }
}

fn crear(disp: &ID3D11Device, cfg: Config) -> Result<Activo, String> {
    // SAFETY: dispositivo NVIDIA vivo del visor.
    let rtx = unsafe { RtxVideo::nuevo(disp.as_raw(), cfg) }.map_err(|e| e.to_string())?;
    let salida = rtx.textura_salida();
    // SAFETY: la salida vive lo que `rtx`, que vive en el mismo `Activo` que la vista.
    let tex = unsafe { ID3D11Texture2D::from_raw_borrowed(&salida) }.ok_or("null output")?;
    let mut srv = None;
    // SAFETY: textura con D3D11_BIND_SHADER_RESOURCE del mismo dispositivo.
    unsafe { disp.CreateShaderResourceView(tex, None, Some(&mut srv)) }
        .map_err(|e| format!("output SRV: {e}"))?;
    Ok(Activo {
        rtx,
        srv: srv.ok_or("null SRV")?,
        cfg,
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn ampliar_a_la_caja() {
        // 1080p en un 4K a pantalla completa: 2x.
        assert_eq!(ampliar((1920, 1080), (3840.0, 2160.0)), Some((3840, 2160)));
        // En una ventana a 150 % (2880×1620 píxeles).
        assert_eq!(ampliar((1920, 1080), (2880.0, 1620.0)), Some((2880, 1620)));
        // Caja con decimales: par y redondeada.
        assert_eq!(ampliar((1920, 1080), (2561.3, 1440.7)), Some((2562, 1440)));
        // Casi igual o más chica: nada.
        assert_eq!(ampliar((1920, 1080), (1990.0, 1119.0)), None);
        assert_eq!(ampliar((1920, 1080), (1280.0, 720.0)), None);
        assert_eq!(ampliar((0, 0), (3840.0, 2160.0)), None);
    }

    #[test]
    fn apagado_no_hace_nada_y_hdr_solo_si_se_pide() {
        let r = RtxVisor::default();
        assert_eq!(r.estado(), Estado::Apagada);
        assert!(!r.quiere_hdr());
        let mut r = RtxVisor {
            hdr: true,
            ..Default::default()
        };
        assert!(r.quiere_hdr());
        r.sin_hdr();
        assert!(!r.quiere_hdr());
    }
}
