// SPDX-License-Identifier: AGPL-3.0-only
// Extra: módulo nuevo de Axolot.
//! RTX Video (driver NVIDIA) para el sink de Remote Play.
//!
//! Cada fotograma NV12 nuevo pasa por el procesador de video de D3D11 con las extensiones de
//! NVIDIA ([`chiaki_nvidia::rtx`]):
//!
//! - **Superresolución**: si la ventana es más grande que el video (con «Ajustar» o «Estirar»),
//!   se amplía al tamaño en que se va a ver y el shader del sink lo dibuja 1:1.
//! - **HDR**: si el monitor de la ventana está en HDR, la salida es HDR10 (PQ, BT.2020) y la
//!   swapchain pasa a `R10G10B10A2` mientras dure ([`RtxSink::salida_hdr`]).
//!
//! A diferencia de NVIDIA VSR con Maxine, no hace falta el SDK ni el decodificador CUDA: el
//! video sigue por D3D11VA sin salir de la GPU. El nivel de calidad y los controles de HDR se
//! eligen en la NVIDIA App (*Sistema → Video*).
//!
//! Sin NVIDIA, sin driver 530+ o si algo falla, se apaga hasta la próxima sesión y el video
//! sigue por el camino normal.
//!
//! Extra: con una **Intel** (Arc o integrada Xe) hace lo mismo con la superresolución de Intel
//! (sin HDR), solo si el video entra en el tamaño hasta el que el driver la aplica
//! ([`chiaki_nvidia::resumen::Resumen::intel_hasta`]: 960×540 en una integrada); con un video
//! más grande no hace nada y el video se dibuja como siempre.

use std::time::{Duration, Instant};

use chiaki_nvidia::rtx::{self as nv, Color, Config, Fabricante, Formato, RtxVideo, Soporte};
use windows::core::Interface as _;
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Device, ID3D11DeviceContext, ID3D11ShaderResourceView, ID3D11Texture2D,
    D3D11_BIND_DECODER, D3D11_BIND_SHADER_RESOURCE, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_NV12, DXGI_FORMAT_P010, DXGI_SAMPLE_DESC,
};

use super::sys::{DrawSource, Nv12Texture, ZoomMode};

/// Por debajo de esto no vale la pena ampliar: la ventana mide casi lo mismo que el video.
const MINIMO: f32 = 1.05;
/// Cuánto tiene que durar un tamaño de ventana nuevo antes de rehacer el procesador.
pub const QUIETO: Duration = Duration::from_millis(300);

/// Estado para el HUD y las estadísticas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum EstadoRtx {
    /// Ajustes apagados.
    #[default]
    Apagada = 0,
    /// El último fotograma salió ampliado con la superresolución.
    Vsr = 1,
    /// El último fotograma salió en HDR (sin ampliar).
    Hdr = 2,
    /// Superresolución y HDR a la vez.
    VsrHdr = 3,
    /// Nada que hacer: la ventana no es más grande y el monitor no está en HDR.
    SinCambios = 4,
    /// No es NVIDIA, el driver no lo tiene o algo falló: apagada hasta la próxima sesión.
    NoDisponible = 5,
    /// Extra: el último fotograma salió ampliado con la superresolución de Intel.
    VsrIntel = 6,
    /// Extra: superresolución de Intel pedida, pero el video es más grande de lo que el driver
    /// amplía (ver [`chiaki_nvidia::resumen::Resumen::intel_hasta`]): se dibuja tal cual.
    VideoGrande = 7,
}

impl EstadoRtx {
    /// Del valor guardado en un `AtomicU8`.
    pub fn desde_u8(v: u8) -> EstadoRtx {
        match v {
            1 => EstadoRtx::Vsr,
            2 => EstadoRtx::Hdr,
            3 => EstadoRtx::VsrHdr,
            4 => EstadoRtx::SinCambios,
            5 => EstadoRtx::NoDisponible,
            6 => EstadoRtx::VsrIntel,
            7 => EstadoRtx::VideoGrande,
            _ => EstadoRtx::Apagada,
        }
    }

    /// ¿El último fotograma salió por RTX Video?
    pub fn activa(self) -> bool {
        matches!(
            self,
            EstadoRtx::Vsr | EstadoRtx::Hdr | EstadoRtx::VsrHdr | EstadoRtx::VsrIntel
        )
    }

    /// ¿El último fotograma salió ampliado con la superresolución (de NVIDIA o de Intel)?
    pub fn superresolucion(self) -> bool {
        matches!(
            self,
            EstadoRtx::Vsr | EstadoRtx::VsrHdr | EstadoRtx::VsrIntel
        )
    }

    /// Texto corto para el HUD: «RTX VSR», «RTX HDR», «RTX VSR · HDR», «Intel VSR».
    pub fn etiqueta(self) -> Option<&'static str> {
        match self {
            EstadoRtx::Vsr => Some("RTX VSR"),
            EstadoRtx::Hdr => Some("RTX HDR"),
            EstadoRtx::VsrHdr => Some("RTX VSR · HDR"),
            EstadoRtx::VsrIntel => Some("Intel VSR"),
            _ => None,
        }
    }
}

/// ¿Hay RTX Video en esta PC? `(superresolución, HDR)`, según la GPU en uso y su driver
/// ([`chiaki_nvidia::resumen`], calculado una vez). La sesión lo usa para no forzar el
/// decodificador CUDA de Maxine cuando no hace falta.
pub fn disponible() -> (bool, bool) {
    let r = chiaki_nvidia::resumen::resumen();
    (r.rtx_vsr(), r.rtx_hdr())
}

/// Extra: ¿hay superresolución de Intel en esta PC (con algún tamaño de video)?
pub fn intel_disponible() -> bool {
    chiaki_nvidia::resumen::resumen().intel_vsr()
}

/// Extra: lo que hay que pedirle al sink (`vsr`) según los ajustes: RTX Video Super Resolution
/// con una NVIDIA (`rtx`) o la de Intel con una Intel (`intel`), solo si esta PC la tiene.
pub fn pedir_vsr(rtx: bool, intel: bool) -> bool {
    let (hay_rtx, _) = disponible();
    (rtx && hay_rtx) || (intel && intel_disponible())
}

/// Tamaño al que conviene llevar `video` para verlo en `ventana`, o `None` si no se amplía.
/// Siempre par y sin pasarse de la ventana. Con zoom no se amplía (se recorta).
pub fn objetivo(video: (u32, u32), ventana: (u32, u32), zoom: ZoomMode) -> Option<(u32, u32)> {
    let (vw, vh) = (video.0 as f32, video.1 as f32);
    let (ww, wh) = (ventana.0 as f32, ventana.1 as f32);
    if vw < 16.0 || vh < 16.0 || ww < 16.0 || wh < 16.0 {
        return None;
    }
    let (sx, sy) = match zoom {
        ZoomMode::Fit => {
            let s = (ww / vw).min(wh / vh);
            (s, s)
        }
        ZoomMode::Stretch => (ww / vw, wh / vh),
        ZoomMode::Zoom => return None,
    };
    if sx < 1.0 || sy < 1.0 || sx.max(sy) < MINIMO {
        return None;
    }
    let par = |v: f32| ((v / 2.0).floor() as u32 * 2).max(2);
    Some((par(vw * sx), par(vh * sy)))
}

/// Qué pide la sesión para el próximo fotograma.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pedido {
    /// Superresolución encendida en Ajustes (la de NVIDIA o, con una Intel, la de Intel).
    pub vsr: bool,
    /// RTX Video HDR encendido en Ajustes **y** el monitor de la ventana en HDR.
    pub hdr: bool,
}

struct Activo {
    rtx: RtxVideo,
    /// Copia NV12 del fotograma con `D3D11_BIND_DECODER` (la del sink no sirve de entrada).
    copia: ID3D11Texture2D,
    srv: ID3D11ShaderResourceView,
    cfg: Config,
}

/// RTX Video del sink: vive en el hilo de render.
pub(crate) struct RtxSink {
    estado: EstadoRtx,
    soporte: Option<Soporte>,
    activo: Option<Activo>,
    /// Configuración pedida que aún no se aplica (solo cambió la ventana), y desde cuándo.
    pendiente: Option<(Config, Instant)>,
    /// El último fotograma está en la salida.
    vigente: bool,
    /// El HDR no se pudo usar (swapchain): no volver a pedirlo en esta sesión.
    sin_hdr: bool,
}

impl RtxSink {
    pub fn new() -> RtxSink {
        RtxSink {
            estado: EstadoRtx::Apagada,
            soporte: None,
            activo: None,
            pendiente: None,
            vigente: false,
            sin_hdr: false,
        }
    }

    pub fn estado(&self) -> EstadoRtx {
        self.estado
    }

    /// Ajustes apagados: suelta el procesador.
    pub fn apagar(&mut self) {
        self.vigente = false;
        self.activo = None;
        self.pendiente = None;
        if self.estado != EstadoRtx::NoDisponible {
            self.estado = EstadoRtx::Apagada;
        }
    }

    /// El siguiente fotograma no es NV12 (p. ej. la salida de Maxine): no dibujar el nuestro.
    pub fn invalidar(&mut self) {
        self.vigente = false;
    }

    /// Lo que hay que dibujar si el último fotograma salió por RTX Video: la textura y su tamaño.
    pub fn fuente(&self) -> Option<(DrawSource<'_>, (u32, u32))> {
        if !self.vigente {
            return None;
        }
        let a = self.activo.as_ref()?;
        Some((DrawSource::Rgba(&a.srv), a.cfg.salida))
    }

    /// ¿Lo que hay que dibujar es HDR10 (RTX Video HDR, o un video que ya es HDR10)?
    pub fn salida_hdr(&self) -> bool {
        self.vigente && self.activo.as_ref().is_some_and(|a| a.cfg.salida_hdr())
    }

    /// La swapchain no pudo pasar a HDR10: seguir sin HDR (y no dibujar este fotograma HDR).
    pub fn sin_hdr(&mut self) {
        tracing::warn!("GPU-Sink: RTX Video HDR off: the window does not support HDR10");
        self.sin_hdr = true;
        self.vigente = false;
        if self.activo.as_ref().is_some_and(|a| a.cfg.hdr) {
            self.activo = None;
        }
    }

    /// Procesa el fotograma NV12 nuevo que acaba de copiarse en `fuente` (de `video` píxeles)
    /// para una ventana de `ventana` píxeles. Si no puede o no hace falta, deja que se dibuje
    /// `fuente` tal cual.
    #[allow(clippy::too_many_arguments)]
    pub fn procesar(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        fuente: &Nv12Texture,
        video: (u32, u32),
        ventana: (u32, u32),
        zoom: ZoomMode,
        pedido: Pedido,
    ) {
        self.vigente = false;
        if self.estado == EstadoRtx::NoDisponible {
            return;
        }
        if !pedido.vsr && !pedido.hdr {
            return self.apagar();
        }
        // 1. ¿Qué tiene el driver? (una vez por sesión)
        let soporte = match self.soporte {
            Some(s) => s,
            None => {
                // SAFETY: `device` es el ID3D11Device vivo del sink, en su hilo.
                match unsafe { nv::soporte(device.as_raw()) } {
                    Ok(s) if s.superresolucion || s.hdr => {
                        tracing::info!(
                            "GPU-Sink: driver video processing available ({:?}; super resolution: {}, HDR: {})",
                            s.fabricante,
                            s.superresolucion,
                            s.hdr
                        );
                        self.soporte = Some(s);
                        s
                    }
                    Ok(_) => return self.fallar("the driver does not support RTX Video".into()),
                    Err(e) => return self.fallar(e.to_string()),
                }
            }
        };
        let c = chiaki_media::colorimetria::actual();
        // HDR10 de la PS5 (P010, PQ): ya es HDR, solo la superresolución. En NV12 de 8 bits (la
        // ruta por CPU) no: el procesador no lo toma, se dibuja tal cual.
        let p010 = es_p010(&fuente.texture);
        if c.pq && !p010 {
            self.estado = EstadoRtx::SinCambios;
            self.pendiente = None;
            return;
        }
        let intel = soporte.fabricante == Fabricante::Intel;
        let vsr = pedido.vsr && soporte.superresolucion;
        let hdr = pedido.hdr && soporte.hdr && !self.sin_hdr && !c.pq;
        // Extra: con Intel, solo si el driver amplía un video de este tamaño (si no, el
        // procesador escalaría igual que el shader del sink: nada que ganar).
        if intel && !hdr && vsr && !chiaki_nvidia::resumen::resumen().intel_vsr_para(video) {
            self.estado = EstadoRtx::VideoGrande;
            self.pendiente = None;
            self.activo = None;
            return;
        }
        let amplia = objetivo(video, ventana, zoom);
        if amplia.is_none() && !hdr {
            self.estado = EstadoRtx::SinCambios;
            self.pendiente = None;
            return;
        }
        let color = match (c.pq, c.matriz, c.completo) {
            (true, ..) => Color::Bt2020Pq,
            (false, chiaki_media::colorimetria::Matriz::Bt601, false) => Color::Bt601Limitado,
            (false, chiaki_media::colorimetria::Matriz::Bt601, true) => Color::Bt601Completo,
            (false, _, false) => Color::Bt709Limitado,
            (false, _, true) => Color::Bt709Completo,
        };
        let cfg = Config {
            entrada: video,
            salida: amplia.unwrap_or(video),
            formato: if p010 { Formato::P010 } else { Formato::Nv12 },
            color,
            superresolucion: vsr,
            hdr,
        };

        // 2. Procesador para esta configuración: ya, si no hay uno utilizable; si solo cambió
        //    la ventana, cuando el tamaño nuevo lleve un rato quieto.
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
                self.activo = None; // Soltar el anterior antes de crear el nuevo (VRAM).
                let t = Instant::now();
                match crear(device, cfg) {
                    Ok(a) => {
                        tracing::info!(
                            "GPU-Sink: RTX Video {}×{} → {}×{} (super resolution: {}, HDR: {}, {:.1} ms)",
                            cfg.entrada.0,
                            cfg.entrada.1,
                            cfg.salida.0,
                            cfg.salida.1,
                            a.rtx.superresolucion(),
                            cfg.hdr,
                            t.elapsed().as_secs_f64() * 1000.0
                        );
                        self.activo = Some(a);
                    }
                    Err(e) => return self.fallar(e),
                }
            }
        }

        // 3. Copiar el fotograma a nuestra entrada y procesar.
        let Some(a) = self.activo.as_mut() else {
            return;
        };
        // SAFETY: las dos son NV12 (o P010) del mismo tamaño y dispositivo; contexto inmediato del hilo
        // de render (FFmpeg solo decodifica en él, con la protección multihilo del dispositivo).
        unsafe { context.CopyResource(&a.copia, &fuente.texture) };
        // SAFETY: `copia` es NV12 del tamaño de la configuración, del mismo dispositivo.
        match unsafe { a.rtx.procesar(a.copia.as_raw(), 0) } {
            Ok(()) => {
                self.vigente = true;
                let vsr_activa = a.rtx.superresolucion();
                let intel = a.rtx.fabricante() == Fabricante::Intel;
                self.estado = match (vsr_activa, a.cfg.hdr) {
                    (true, true) => EstadoRtx::VsrHdr,
                    (true, false) if intel => EstadoRtx::VsrIntel,
                    (true, false) => EstadoRtx::Vsr,
                    (false, true) => EstadoRtx::Hdr,
                    // Ampliado por el procesador sin la superresolución (no la pidió el usuario).
                    (false, false) => EstadoRtx::SinCambios,
                };
            }
            Err(e) => self.fallar(format!("VideoProcessorBlt: {e}")),
        }
    }

    fn fallar(&mut self, motivo: String) {
        tracing::warn!("GPU-Sink: driver video processing off until the next session: {motivo}");
        self.estado = EstadoRtx::NoDisponible;
        self.vigente = false;
        self.activo = None;
        self.pendiente = None;
    }
}

/// ¿La textura es P010 (HEVC Main10)?
pub fn es_p010(t: &ID3D11Texture2D) -> bool {
    let mut d = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: textura viva.
    unsafe { t.GetDesc(&mut d) };
    d.Format == DXGI_FORMAT_P010
}

fn crear(device: &ID3D11Device, cfg: Config) -> Result<Activo, String> {
    // SAFETY: dispositivo NVIDIA vivo del sink.
    let rtx = unsafe { RtxVideo::nuevo(device.as_raw(), cfg) }.map_err(|e| e.to_string())?;
    let desc = D3D11_TEXTURE2D_DESC {
        Width: cfg.entrada.0,
        Height: cfg.entrada.1,
        MipLevels: 1,
        ArraySize: 1,
        Format: if cfg.formato == Formato::P010 {
            DXGI_FORMAT_P010
        } else {
            DXGI_FORMAT_NV12
        },
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_DECODER.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let mut copia = None;
    // SAFETY: descripción válida en la pila.
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut copia)) }
        .map_err(|e| format!("NV12 texture: {e}"))?;
    let copia = copia.ok_or("null NV12 texture")?;
    let salida = rtx.textura_salida();
    // SAFETY: la salida vive lo que `rtx`, que vive en el mismo `Activo` que la vista.
    let tex = unsafe { ID3D11Texture2D::from_raw_borrowed(&salida) }.ok_or("null output")?;
    let mut srv = None;
    // SAFETY: textura con D3D11_BIND_SHADER_RESOURCE del mismo dispositivo.
    unsafe { device.CreateShaderResourceView(tex, None, Some(&mut srv)) }
        .map_err(|e| format!("output SRV: {e}"))?;
    Ok(Activo {
        rtx,
        copia,
        srv: srv.ok_or("null SRV")?,
        cfg,
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn objetivo_hasta_la_ventana_sin_tope() {
        let fit = ZoomMode::Fit;
        // 1080p en un 4K: 2x exacto.
        assert_eq!(
            objetivo((1920, 1080), (3840, 2160), fit),
            Some((3840, 2160))
        );
        // 720p en 4K: hasta la ventana (sin el tope de 2x de VideoSR de AMD).
        assert_eq!(objetivo((1280, 720), (3840, 2160), fit), Some((3840, 2160)));
        // 4K a 150 % con la ventana a media pantalla.
        assert_eq!(
            objetivo((1920, 1080), (2880, 1620), fit),
            Some((2880, 1620))
        );
        // 16:10: manda el ancho.
        assert_eq!(
            objetivo((1920, 1080), (2560, 1600), fit),
            Some((2560, 1440))
        );
        // Impar: par y sin pasarse.
        assert_eq!(
            objetivo((1920, 1080), (2561, 1441), fit),
            Some((2560, 1440))
        );
        // Igual, casi igual o más chica: nada.
        assert_eq!(objetivo((1920, 1080), (1920, 1080), fit), None);
        assert_eq!(objetivo((1920, 1080), (1990, 1120), fit), None);
        assert_eq!(objetivo((1920, 1080), (1280, 720), fit), None);
    }

    #[test]
    fn objetivo_estirar_y_zoom() {
        assert_eq!(
            objetivo((1920, 1080), (2560, 1600), ZoomMode::Stretch),
            Some((2560, 1600))
        );
        assert_eq!(
            objetivo((1920, 1080), (2560, 1000), ZoomMode::Stretch),
            None
        );
        assert_eq!(objetivo((1920, 1080), (3840, 2160), ZoomMode::Zoom), None);
        assert_eq!(objetivo((0, 0), (3840, 2160), ZoomMode::Fit), None);
    }

    #[test]
    fn estado_ida_y_vuelta() {
        for e in [
            EstadoRtx::Apagada,
            EstadoRtx::Vsr,
            EstadoRtx::Hdr,
            EstadoRtx::VsrHdr,
            EstadoRtx::SinCambios,
            EstadoRtx::NoDisponible,
            EstadoRtx::VsrIntel,
            EstadoRtx::VideoGrande,
        ] {
            assert_eq!(EstadoRtx::desde_u8(e as u8), e);
        }
        assert_eq!(EstadoRtx::VsrIntel.etiqueta(), Some("Intel VSR"));
        assert!(EstadoRtx::VsrIntel.activa() && EstadoRtx::VsrIntel.superresolucion());
        assert!(!EstadoRtx::VideoGrande.activa());
        assert_eq!(EstadoRtx::VideoGrande.etiqueta(), None);
        assert!(!EstadoRtx::Hdr.superresolucion());
        assert!(EstadoRtx::VsrHdr.activa());
        assert!(!EstadoRtx::SinCambios.activa());
        assert_eq!(EstadoRtx::Hdr.etiqueta(), Some("RTX HDR"));
        assert_eq!(EstadoRtx::NoDisponible.etiqueta(), None);
    }

    #[test]
    fn sin_nvidia_se_apaga_limpio() {
        // Pedido apagado: nada, ni siquiera consulta el driver.
        let mut r = RtxSink::new();
        assert_eq!(r.estado(), EstadoRtx::Apagada);
        assert!(r.fuente().is_none());
        assert!(!r.salida_hdr());
        r.fallar("prueba".into());
        assert_eq!(r.estado(), EstadoRtx::NoDisponible);
        // Apagar no borra «no disponible» (hasta la próxima sesión).
        r.apagar();
        assert_eq!(r.estado(), EstadoRtx::NoDisponible);
    }

    /// Textura NV12 del sink con un degradado (datos iniciales + copia; sin `update_nv12`).
    fn nv12(device: &ID3D11Device, ctx: &ID3D11DeviceContext, w: u32, h: u32) -> Nv12Texture {
        use windows::Win32::Graphics::Direct3D11::D3D11_SUBRESOURCE_DATA;
        let t = super::super::sys::create_nv12_texture(device, w, h).unwrap();
        let mut datos: Vec<u8> = (0..w * h).map(|i| ((i % w) * 255 / w) as u8).collect();
        datos.resize((w * h * 3 / 2) as usize, 128);
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_NV12,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let ini = D3D11_SUBRESOURCE_DATA {
            pSysMem: datos.as_ptr().cast(),
            SysMemPitch: w,
            SysMemSlicePitch: 0,
        };
        let mut origen = None;
        // SAFETY: datos NV12 contiguos de w×h, vivos durante la llamada.
        unsafe {
            device
                .CreateTexture2D(&desc, Some(&ini), Some(&mut origen))
                .unwrap();
            ctx.CopyResource(&t.texture, &origen.unwrap());
        }
        t
    }

    /// Con una GPU que no es NVIDIA (WARP, también en CI): no disponible, sin pánico, y el
    /// video sigue por el camino normal.
    #[test]
    fn en_otra_gpu_se_apaga_limpio() {
        use windows::Win32::Foundation::HMODULE;
        use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
        use windows::Win32::Graphics::Direct3D11::{
            D3D11CreateDevice, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
        };
        let (mut d, mut c) = (None, None);
        // SAFETY: dispositivo WARP de prueba.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d),
                None,
                Some(&mut c),
            )
            .unwrap()
        };
        let (d, c) = (d.unwrap(), c.unwrap());
        // Sin subir nada: con una GPU que no es NVIDIA no se llega a leer la textura (y subir
        // NV12 con UpdateSubresource en WARP no es fiable).
        let fuente = super::super::sys::create_nv12_texture(&d, 1280, 720).unwrap();
        let mut r = RtxSink::new();
        let pedido = Pedido {
            vsr: true,
            hdr: true,
        };
        r.procesar(
            &d,
            &c,
            &fuente,
            (1280, 720),
            (2560, 1440),
            ZoomMode::Fit,
            pedido,
        );
        assert_eq!(r.estado(), EstadoRtx::NoDisponible);
        assert!(r.fuente().is_none());
        assert!(!r.salida_hdr());
    }

    /// En la RTX: 1080p en una ventana 4K sale ampliado a 4K por RTX Video, y con HDR en 10 bits.
    /// `cargo test -p chiaki-render rtx_en_la_gpu_nvidia -- --ignored --nocapture`.
    #[test]
    #[ignore = "necesita una GeForce RTX con driver 545+"]
    fn rtx_en_la_gpu_nvidia() {
        let gpu = chiaki_nvidia::adaptador::preferido().expect("sin GPU");
        assert!(gpu.es_nvidia(), "la GPU en uso no es NVIDIA: {gpu:?}");
        let luid = windows::Win32::Foundation::LUID {
            LowPart: gpu.luid.0,
            HighPart: gpu.luid.1,
        };
        let (d, c) = super::super::amd_sr::dispositivo(Some(luid)).unwrap();
        let fuente = nv12(&d, &c, 1920, 1080);
        let mut r = RtxSink::new();
        let solo_vsr = Pedido {
            vsr: true,
            hdr: false,
        };
        r.procesar(
            &d,
            &c,
            &fuente,
            (1920, 1080),
            (3840, 2160),
            ZoomMode::Fit,
            solo_vsr,
        );
        assert_eq!(r.estado(), EstadoRtx::Vsr);
        assert_eq!(r.fuente().map(|f| f.1), Some((3840, 2160)));
        assert!(!r.salida_hdr());
        // Ventana nueva: sigue la salida anterior hasta que el tamaño lleva QUIETO sin cambiar.
        r.procesar(
            &d,
            &c,
            &fuente,
            (1920, 1080),
            (2880, 1620),
            ZoomMode::Fit,
            solo_vsr,
        );
        assert_eq!(r.fuente().map(|f| f.1), Some((3840, 2160)));
        std::thread::sleep(QUIETO + Duration::from_millis(50));
        r.procesar(
            &d,
            &c,
            &fuente,
            (1920, 1080),
            (2880, 1620),
            ZoomMode::Fit,
            solo_vsr,
        );
        assert_eq!(r.fuente().map(|f| f.1), Some((2880, 1620)));
        // HDR (monitor en HDR): se rehace ya y la salida es HDR10.
        let con_hdr = Pedido {
            vsr: true,
            hdr: true,
        };
        r.procesar(
            &d,
            &c,
            &fuente,
            (1920, 1080),
            (2880, 1620),
            ZoomMode::Fit,
            con_hdr,
        );
        assert_eq!(r.estado(), EstadoRtx::VsrHdr);
        assert!(r.salida_hdr());
        // Ventana como el video y sin HDR: nada que hacer.
        r.procesar(
            &d,
            &c,
            &fuente,
            (1920, 1080),
            (1920, 1080),
            ZoomMode::Fit,
            solo_vsr,
        );
        assert_eq!(r.estado(), EstadoRtx::SinCambios);
        assert!(r.fuente().is_none());
        // Solo HDR a 1:1.
        let solo_hdr = Pedido {
            vsr: false,
            hdr: true,
        };
        r.procesar(
            &d,
            &c,
            &fuente,
            (1920, 1080),
            (1920, 1080),
            ZoomMode::Fit,
            solo_hdr,
        );
        assert_eq!(r.estado(), EstadoRtx::Hdr);
        assert_eq!(r.fuente().map(|f| f.1), Some((1920, 1080)));
    }
}
