// SPDX-License-Identifier: AGPL-3.0-only
//! Superresolución AMD (AMF VideoSR) para el sink de Remote Play.
//!
//! Con una Radeon, cada fotograma NV12 nuevo se reescala con VideoSR (el FSR 1 de AMD para
//! video) al tamaño en que se va a ver, y el shader del sink lo dibuja 1:1. La idea viene de
//! Veyra-NRVideo (GPL-3.0); aquí está reimplementada sobre `chiaki-amf`.
//!
//! - Solo cuando la imagen se amplía, con «Ajustar» o «Estirar» (con zoom no), y como mucho al
//!   doble: más allá, el shader escala el resto.
//! - El primer `VideoSr` de un proceso hace que el driver compile shaders (segundos). Un hilo
//!   aparte lo crea antes en su propio dispositivo del mismo adaptador; mientras tanto el video
//!   se dibuja sin superresolución.
//! - Un tamaño de ventana nuevo se aplica cuando lleva [`QUIETO`] sin cambiar (reconstruir
//!   cuesta decenas de ms); hasta entonces se sigue usando la salida anterior.
//! - Cualquier error la apaga hasta la próxima sesión; el video sigue por el camino normal.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chiaki_amf::{Amf, Formato, VideoSr};
use windows::core::Interface as _;
use windows::Win32::Foundation::{HMODULE, LUID};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0,
    D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_BOX,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter, IDXGIDevice, IDXGIFactory1,
};

use super::sys::{self, DrawSource, Nv12Texture, ZoomMode};

/// Ampliación máxima con VideoSR (como FSR 1).
const MAXIMO: f32 = 2.0;
/// Por debajo de esto no vale la pena: la ventana mide casi lo mismo que el video.
const MINIMO: f32 = 1.05;
/// Cuánto tiene que durar un tamaño de ventana nuevo antes de reconstruir VideoSR.
pub const QUIETO: Duration = Duration::from_millis(300);
/// `HQScalerSharpness` de AMF: 0 afila lo máximo, 2 casi nada; 0.5 es su valor por defecto.
const NITIDEZ: f32 = 0.5;

/// Estado para el HUD y las estadísticas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum EstadoSr {
    /// Ajuste apagado.
    #[default]
    Apagada = 0,
    /// Compilando shaders del driver la primera vez.
    Preparando = 1,
    /// El último fotograma salió por VideoSR.
    Activa = 2,
    /// La ventana no es más grande que el video (o hay zoom): no hace falta.
    SinAmpliar = 3,
    /// No es una GPU AMD, falta el runtime o algo falló: apagada hasta la próxima sesión.
    NoDisponible = 4,
}

impl EstadoSr {
    pub fn desde_u8(v: u8) -> EstadoSr {
        match v {
            1 => EstadoSr::Preparando,
            2 => EstadoSr::Activa,
            3 => EstadoSr::SinAmpliar,
            4 => EstadoSr::NoDisponible,
            _ => EstadoSr::Apagada,
        }
    }
}

/// Tamaño al que conviene reescalar `video` para verlo en `ventana`, o `None` si no se amplía.
/// Siempre par (NV12), sin pasar de la ventana ni del doble del video.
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
    // VideoSR amplía: si un eje se reduce (estirar a otra proporción), no se usa.
    if sx < 1.0 || sy < 1.0 || sx.max(sy) < MINIMO {
        return None;
    }
    let par = |v: f32| ((v / 2.0).floor() as u32 * 2).max(2);
    Some((par(vw * sx.min(MAXIMO)), par(vh * sy.min(MAXIMO))))
}

/// VideoSR para un par de tamaños, con su textura de destino propia (con SRV de planos).
struct Escalado {
    vsr: VideoSr,
    entrada: (u32, u32),
    salida: (u32, u32),
    destino: Nv12Texture,
}

/// Tamaños pedidos (video, salida) que aún no se aplican, y desde cuándo.
type Pendiente = ((u32, u32), (u32, u32), Instant);

/// Superresolución del sink: vive en el hilo de render.
pub(crate) struct SuperResolucion {
    estado: EstadoSr,
    amf: Option<Amf>,
    /// `Some` desde que se lanzó el calentamiento; `true` cuando terminó.
    preparado: Option<Arc<AtomicBool>>,
    escalado: Option<Escalado>,
    /// Tamaños pedidos que aún no se aplican, y desde cuándo.
    pendiente: Option<Pendiente>,
    /// El último fotograma está en `escalado.destino`.
    vigente: bool,
}

impl SuperResolucion {
    pub fn new() -> SuperResolucion {
        SuperResolucion {
            estado: EstadoSr::Apagada,
            amf: None,
            preparado: None,
            escalado: None,
            pendiente: None,
            vigente: false,
        }
    }

    pub fn estado(&self) -> EstadoSr {
        self.estado
    }

    /// El ajuste está apagado: libera VideoSR (AMF queda cargado por si se vuelve a encender).
    pub fn apagar(&mut self) {
        self.vigente = false;
        self.escalado = None;
        self.pendiente = None;
        if self.estado != EstadoSr::NoDisponible {
            self.estado = EstadoSr::Apagada;
        }
    }

    /// El siguiente fotograma no es NV12 (p. ej. la salida de NVIDIA VSR): no dibujar el nuestro.
    pub fn invalidar(&mut self) {
        self.vigente = false;
    }

    /// Lo que hay que dibujar si el último fotograma salió por VideoSR: la textura y su tamaño.
    pub fn fuente(&self) -> Option<(DrawSource<'_>, (u32, u32))> {
        if !self.vigente {
            return None;
        }
        let e = self.escalado.as_ref()?;
        Some((
            DrawSource::Nv12(&e.destino.srv_y, &e.destino.srv_uv),
            e.salida,
        ))
    }

    /// Reescala el fotograma NV12 nuevo que acaba de copiarse en `fuente` (de `video` píxeles)
    /// para una ventana de `ventana` píxeles. Si no puede o no hace falta, deja que se dibuje
    /// `fuente` tal cual.
    pub fn procesar(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        fuente: &Nv12Texture,
        video: (u32, u32),
        ventana: (u32, u32),
        zoom: ZoomMode,
    ) {
        self.vigente = false;
        if self.estado == EstadoSr::NoDisponible {
            return;
        }
        let Some(salida) = objetivo(video, ventana, zoom) else {
            self.estado = EstadoSr::SinAmpliar;
            self.pendiente = None;
            return;
        };

        // 1. Que el driver ya haya compilado sus shaders (hilo aparte).
        let listo = match &self.preparado {
            Some(p) => p.load(Ordering::Acquire),
            None => {
                self.preparado = Some(calentar(device));
                false
            }
        };
        if !listo {
            self.estado = EstadoSr::Preparando;
            return;
        }

        // 2. AMF sobre el dispositivo del sink.
        if self.amf.is_none() {
            // SAFETY: `device` es un ID3D11Device válido que vive más que `self.amf`
            // (RenderState suelta `sr` antes que `d3d`).
            match unsafe { Amf::cargar(device.as_raw()) } {
                Ok(amf) => self.amf = Some(amf),
                Err(err) => return self.fallar(format!("AMF: {err}")),
            }
        }

        // 3. VideoSR para estos tamaños: ya, si no hay ninguno utilizable; si solo cambió la
        //    ventana, cuando el tamaño nuevo lleve un rato quieto.
        let actual = self.escalado.as_ref().map(|e| (e.entrada, e.salida));
        if actual == Some((video, salida)) {
            self.pendiente = None;
        } else {
            let ahora = Instant::now();
            let estable = match self.pendiente {
                Some((v, s, desde)) if v == video && s == salida => {
                    ahora.duration_since(desde) >= QUIETO
                }
                _ => {
                    self.pendiente = Some((video, salida, ahora));
                    false
                }
            };
            let sin_utilizable = self.escalado.as_ref().is_none_or(|e| e.entrada != video);
            if sin_utilizable || estable {
                self.pendiente = None;
                // Soltar el anterior antes de crear el nuevo (VRAM).
                self.escalado = None;
                let amf = self.amf.as_ref().expect("loaded above");
                let t = Instant::now();
                match crear(amf, device, video, salida) {
                    Ok(e) => {
                        tracing::info!(
                            "GPU-Sink: AMD super resolution {}×{} → {}×{} ({:?}, {:.0} ms)",
                            video.0,
                            video.1,
                            salida.0,
                            salida.1,
                            e.vsr.algoritmo(),
                            t.elapsed().as_secs_f64() * 1000.0
                        );
                        self.escalado = Some(e);
                    }
                    Err(err) => return self.fallar(err),
                }
            }
        }

        // 4. Reescalar y copiar a nuestra textura (la de AMF se recicla al soltarla).
        let Some(e) = self.escalado.as_mut() else {
            return;
        };
        // SAFETY: `fuente.texture` es del mismo dispositivo, NV12 y de tamaño `video` (lo
        // comprueba AMF); el contexto inmediato lo usa este hilo (FFmpeg solo hace llamadas de
        // decodificación, serializadas por la protección multihilo del dispositivo).
        let resultado = unsafe { e.vsr.procesar(fuente.texture.as_raw()) };
        let copiado = resultado
            .map_err(|err| format!("VideoSR: {err}"))
            .and_then(|tex| {
                let raw = tex.as_raw();
                // SAFETY: `tex` vive hasta el final de este bloque y su textura es NV12 del mismo
                // dispositivo, al menos del tamaño de salida.
                let origen = unsafe { ID3D11Texture2D::from_raw_borrowed(&raw) }
                    .ok_or_else(|| "VideoSR: null output texture".to_owned())?;
                let caja = D3D11_BOX {
                    left: 0,
                    top: 0,
                    front: 0,
                    right: e.salida.0,
                    bottom: e.salida.1,
                    back: 1,
                };
                unsafe {
                    context.CopySubresourceRegion(
                        &e.destino.texture,
                        0,
                        0,
                        0,
                        0,
                        origen,
                        0,
                        Some(&caja),
                    )
                };
                Ok(())
            });
        // AMF deja su estado en el contexto inmediato (shaders, input layout, blend...):
        // `draw_and_present` parte de los valores por defecto.
        unsafe { context.ClearState() };
        match copiado {
            Ok(()) => {
                self.vigente = true;
                self.estado = EstadoSr::Activa;
            }
            Err(err) => self.fallar(err),
        }
    }

    fn fallar(&mut self, motivo: String) {
        tracing::warn!("GPU-Sink: AMD super resolution off until the next session: {motivo}");
        self.estado = EstadoSr::NoDisponible;
        self.vigente = false;
        self.escalado = None;
        self.pendiente = None;
        self.amf = None;
    }
}

fn crear(
    amf: &Amf,
    device: &ID3D11Device,
    entrada: (u32, u32),
    salida: (u32, u32),
) -> Result<Escalado, String> {
    let vsr = VideoSr::nuevo(amf, Formato::Nv12, entrada, salida, NITIDEZ)
        .map_err(|e| format!("VideoSR {entrada:?} → {salida:?}: {e}"))?;
    let destino = sys::create_nv12_texture(device, salida.0, salida.1)
        .map_err(|e| format!("NV12 texture {salida:?}: {e}"))?;
    Ok(Escalado {
        vsr,
        entrada,
        salida,
        destino,
    })
}

/// Lanza el hilo que crea un VideoSR de prueba en un dispositivo propio del mismo adaptador,
/// para que el driver compile y guarde sus shaders sin frenar el video. La bandera se pone en
/// `true` al terminar, también si falló (la creación real dirá por qué).
fn calentar(device: &ID3D11Device) -> Arc<AtomicBool> {
    let listo = Arc::new(AtomicBool::new(false));
    let luid = luid_de(device);
    let bandera = Arc::clone(&listo);
    let hilo = std::thread::Builder::new()
        .name("videosr-amd".into())
        .spawn(move || {
            let t = Instant::now();
            let r = (|| -> Result<(), String> {
                let (dev, _ctx) = dispositivo(luid)?;
                // SAFETY: dispositivo propio de este hilo, vivo durante el bloque.
                let amf = unsafe { Amf::cargar(dev.as_raw()) }.map_err(|e| e.to_string())?;
                VideoSr::nuevo(&amf, Formato::Nv12, (1280, 720), (1920, 1080), NITIDEZ)
                    .map_err(|e| e.to_string())?;
                Ok(())
            })();
            match r {
                Ok(()) => tracing::info!(
                    "GPU-Sink: AMD VideoSR prepared in {:.0} ms",
                    t.elapsed().as_secs_f64() * 1000.0
                ),
                Err(e) => tracing::info!("GPU-Sink: could not prepare AMD VideoSR: {e}"),
            }
            bandera.store(true, Ordering::Release);
        });
    if hilo.is_err() {
        listo.store(true, Ordering::Release);
    }
    listo
}

/// LUID del adaptador de `device` (para crear otro dispositivo en la misma GPU).
pub(crate) fn luid_de(device: &ID3D11Device) -> Option<LUID> {
    device
        .cast::<IDXGIDevice>()
        .and_then(|d| unsafe { d.GetAdapter() })
        .and_then(|a| unsafe { a.GetDesc() })
        .map(|d| d.AdapterLuid)
        .ok()
}

/// Un dispositivo D3D11 (11.1 si se puede) en el adaptador `luid`, o en el predeterminado.
pub(crate) fn dispositivo(
    luid: Option<LUID>,
) -> Result<(ID3D11Device, ID3D11DeviceContext), String> {
    unsafe {
        let mut adaptador: Option<IDXGIAdapter> = None;
        if let Some(l) = luid {
            let fabrica: IDXGIFactory1 =
                CreateDXGIFactory1().map_err(|e| format!("CreateDXGIFactory1: {e}"))?;
            let mut i = 0;
            while let Ok(a) = fabrica.EnumAdapters1(i) {
                if a.GetDesc1().is_ok_and(|d| {
                    d.AdapterLuid.LowPart == l.LowPart && d.AdapterLuid.HighPart == l.HighPart
                }) {
                    adaptador = a.cast().ok();
                    break;
                }
                i += 1;
            }
        }
        let tipo = if adaptador.is_some() {
            D3D_DRIVER_TYPE_UNKNOWN
        } else {
            D3D_DRIVER_TYPE_HARDWARE
        };
        let mut device = None;
        let mut context = None;
        D3D11CreateDevice(
            adaptador.as_ref(),
            tipo,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
        .map_err(|e| format!("D3D11CreateDevice: {e}"))?;
        Ok((
            device.ok_or("D3D11CreateDevice: no device")?,
            context.ok_or("D3D11CreateDevice: no context")?,
        ))
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn objetivo_ajustar() {
        let fit = ZoomMode::Fit;
        // 1080p en 1440p y 4K: 1:1 con la ventana.
        assert_eq!(
            objetivo((1920, 1080), (2560, 1440), fit),
            Some((2560, 1440))
        );
        assert_eq!(
            objetivo((1920, 1080), (3840, 2160), fit),
            Some((3840, 2160))
        );
        // 16:10: manda el ancho; la altura sobrante son bandas.
        assert_eq!(
            objetivo((1920, 1080), (2560, 1600), fit),
            Some((2560, 1440))
        );
        // 720p en 4K: hasta el doble; el shader hace el resto.
        assert_eq!(objetivo((1280, 720), (3840, 2160), fit), Some((2560, 1440)));
        // Ancho impar: par y sin pasarse de la ventana.
        assert_eq!(
            objetivo((1920, 1080), (2561, 1441), fit),
            Some((2560, 1440))
        );
        // Igual o casi igual que el video, o más chica: nada.
        assert_eq!(objetivo((1920, 1080), (1920, 1080), fit), None);
        assert_eq!(objetivo((1920, 1080), (1990, 1120), fit), None);
        assert_eq!(objetivo((1920, 1080), (1280, 720), fit), None);
    }

    #[test]
    fn objetivo_estirar_y_zoom() {
        let est = ZoomMode::Stretch;
        assert_eq!(
            objetivo((1920, 1080), (2560, 1600), est),
            Some((2560, 1600))
        );
        // Un eje se reduciría: nada.
        assert_eq!(objetivo((1920, 1080), (2560, 1000), est), None);
        assert_eq!(objetivo((1920, 1080), (2560, 1440), ZoomMode::Zoom), None);
        assert_eq!(objetivo((0, 0), (2560, 1440), ZoomMode::Fit), None);
    }

    #[test]
    fn estado_ida_y_vuelta() {
        for e in [
            EstadoSr::Apagada,
            EstadoSr::Preparando,
            EstadoSr::Activa,
            EstadoSr::SinAmpliar,
            EstadoSr::NoDisponible,
        ] {
            assert_eq!(EstadoSr::desde_u8(e as u8), e);
        }
    }

    /// LUID de la primera GPU AMD (id PCI 0x1002).
    fn luid_amd() -> Option<LUID> {
        unsafe {
            let f: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
            let mut i = 0;
            while let Ok(a) = f.EnumAdapters1(i) {
                let d = a.GetDesc1().ok()?;
                if d.VendorId == 0x1002 {
                    return Some(d.AdapterLuid);
                }
                i += 1;
            }
            None
        }
    }

    /// Fila `y` del plano de luma de una textura NV12 (copia a una de lectura).
    fn fila_luma(
        dev: &ID3D11Device,
        ctx: &ID3D11DeviceContext,
        tex: &ID3D11Texture2D,
        y: u32,
    ) -> Vec<u8> {
        use windows::Win32::Graphics::Direct3D11::{
            D3D11_CPU_ACCESS_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_TEXTURE2D_DESC,
            D3D11_USAGE_STAGING,
        };
        unsafe {
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            tex.GetDesc(&mut desc);
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            desc.MiscFlags = 0;
            let mut lectura = None;
            dev.CreateTexture2D(&desc, None, Some(&mut lectura))
                .unwrap();
            let lectura = lectura.unwrap();
            ctx.CopyResource(&lectura, tex);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            ctx.Map(&lectura, 0, D3D11_MAP_READ, 0, Some(&mut m))
                .unwrap();
            let fila = std::slice::from_raw_parts(
                m.pData.cast::<u8>().add(m.RowPitch as usize * y as usize),
                desc.Width as usize,
            )
            .to_vec();
            ctx.Unmap(&lectura, 0);
            fila
        }
    }

    #[test]
    #[ignore = "necesita una GPU AMD con el driver Adrenalin"]
    fn videosr_nv12_en_la_gpu() {
        let luid = luid_amd().expect("sin GPU AMD");
        let (dev, ctx) = dispositivo(Some(luid)).unwrap();
        let (w, h) = (1920u32, 1080u32);
        let fuente = sys::create_nv12_texture(&dev, w, h).unwrap();
        // Mitad izquierda oscura, derecha clara: un borde vertical en x = 960.
        let y: Vec<u8> = (0..h)
            .flat_map(|_| (0..w).map(|x| if x < w / 2 { 40 } else { 200 }))
            .collect();
        let uv = vec![128u8; (w * h / 2) as usize];
        unsafe { sys::update_nv12(&ctx, &fuente.texture, &y, w as usize, &uv, w as usize, w, h) }
            .unwrap();

        let mut sr = SuperResolucion::new();
        let t0 = Instant::now();
        loop {
            sr.procesar(&dev, &ctx, &fuente, (w, h), (2560, 1440), ZoomMode::Fit);
            if sr.fuente().is_some() {
                break;
            }
            assert_ne!(sr.estado(), EstadoSr::NoDisponible, "falló; mira el log");
            assert!(
                t0.elapsed() < Duration::from_secs(60),
                "no se preparó en 60 s"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        eprintln!(
            "primera salida a los {:.0} ms",
            t0.elapsed().as_secs_f64() * 1000.0
        );
        assert_eq!(sr.estado(), EstadoSr::Activa);
        assert_eq!(sr.fuente().unwrap().1, (2560, 1440));

        let mut tiempos = Vec::new();
        for _ in 0..30 {
            let t = Instant::now();
            sr.procesar(&dev, &ctx, &fuente, (w, h), (2560, 1440), ZoomMode::Fit);
            tiempos.push(t.elapsed());
            assert!(sr.fuente().is_some());
        }
        tiempos.sort();
        eprintln!(
            "procesar (CPU), mediana: {:.2} ms",
            tiempos[15].as_secs_f64() * 1000.0
        );

        // El borde queda en x ≈ 1280 y los dos lados conservan su nivel.
        let destino = &sr.escalado.as_ref().unwrap().destino.texture;
        let fila = fila_luma(&dev, &ctx, destino, 720);
        assert_eq!(fila.len(), 2560);
        assert!(fila[200].abs_diff(40) <= 4, "izquierda: {}", fila[200]);
        assert!(fila[2300].abs_diff(200) <= 4, "derecha: {}", fila[2300]);
        let borde = fila.iter().position(|&v| v > 120).unwrap();
        assert!((1270..=1290).contains(&borde), "borde en {borde}");

        // Ventana nueva: sigue la salida anterior hasta que el tamaño lleva QUIETO sin cambiar.
        sr.procesar(&dev, &ctx, &fuente, (w, h), (3840, 2160), ZoomMode::Fit);
        assert_eq!(sr.fuente().unwrap().1, (2560, 1440));
        std::thread::sleep(QUIETO + Duration::from_millis(50));
        let t = Instant::now();
        sr.procesar(&dev, &ctx, &fuente, (w, h), (3840, 2160), ZoomMode::Fit);
        eprintln!("rehacer a 4K: {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(sr.fuente().unwrap().1, (3840, 2160));

        // Ventana como el video: sin superresolución.
        sr.procesar(&dev, &ctx, &fuente, (w, h), (1920, 1080), ZoomMode::Fit);
        assert!(sr.fuente().is_none());
        assert_eq!(sr.estado(), EstadoSr::SinAmpliar);
    }
}
