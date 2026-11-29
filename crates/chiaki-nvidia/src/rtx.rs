// SPDX-License-Identifier: AGPL-3.0-only
// Extra: crate nuevo de Axolot.
//! **RTX Video** del driver NVIDIA sobre el procesador de video de D3D11 (`VideoProcessorBlt`).
//!
//! El driver NVIDIA agrega dos extensiones privadas al procesador de video, que se activan con
//! `VideoProcessorSetStreamExtension`:
//!
//! - **Superresolución (VSR)**, desde el driver 530 (RTX 30/40; RTX 20 desde el 545).
//! - **RTX Video HDR** («TrueHDR»): convierte video SDR en HDR10, desde el driver 545 y solo
//!   con Windows en HDR. La salida es PQ / BT.2020 en `R10G10B10A2`.
//!
//! Los GUID, las estructuras y los valores son los mismos que usan mpv
//! (`video/filter/vf_d3d11vpp.c`), VLC (`modules/video_output/win32/d3d11_scaler.cpp` y
//! `d3d11_tonemap.cpp`) y Chromium (`ui/gl/swap_chain_presenter.cc`). No hace falta ningún SDK
//! ni DLL: es el propio driver.
//!
//! Lo que la app **no** puede elegir ni saber: el nivel de calidad (1–4) y si el usuario apagó
//! la función se ajustan en la NVIDIA App (*Sistema → Video*) o en el Panel de control de
//! NVIDIA; el driver acepta la llamada igual. Para saber si de verdad actuó hay que comparar la
//! imagen (ver la prueba `tests/gpu.rs`).
//!
//! Extra: el driver de **Intel** (Arc y las integradas Xe) tiene su propia superresolución en el
//! mismo procesador, con otra extensión (`GUID_INTEL_VPE_INTERFACE`: versión y modo en la salida,
//! tipo de escalado en la entrada), tal como la activan Chromium (`ToggleIntelVpSuperResolution`
//! en `ui/gl/swap_chain_presenter.cc`) y VLC. Ahí no hay HDR, y el driver no dice si la tiene
//! (VLC: «detection doesn't work»): lo único fiable es comparar la imagen
//! ([`superresolucion_actua`]).

use core::ffi::c_void;
use core::mem::ManuallyDrop;

use windows::core::{Interface, GUID};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, ID3D11VideoContext, ID3D11VideoContext1,
    ID3D11VideoDevice, ID3D11VideoProcessor, ID3D11VideoProcessorEnumerator,
    ID3D11VideoProcessorEnumerator1, ID3D11VideoProcessorInputView, ID3D11VideoProcessorOutputView,
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_TEX2D_VPIV, D3D11_TEX2D_VPOV,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
    D3D11_VIDEO_PROCESSOR_CONTENT_DESC, D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_INPUT,
    D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_OUTPUT, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_STREAM,
    D3D11_VIDEO_USAGE_PLAYBACK_NORMAL, D3D11_VPIV_DIMENSION_TEXTURE2D,
    D3D11_VPOV_DIMENSION_TEXTURE2D,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
    DXGI_COLOR_SPACE_TYPE, DXGI_COLOR_SPACE_YCBCR_FULL_G22_LEFT_P601,
    DXGI_COLOR_SPACE_YCBCR_FULL_G22_LEFT_P709, DXGI_COLOR_SPACE_YCBCR_STUDIO_G2084_LEFT_P2020,
    DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P601, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
    DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_FORMAT_P010,
    DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_FORMAT_YUY2, DXGI_RATIONAL, DXGI_SAMPLE_DESC,
};

use crate::adaptador::{self, INTEL, NVIDIA};
use crate::Error;

/// Extra: de quién es el driver, que decide qué extensión se usa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fabricante {
    /// RTX Video (superresolución y HDR).
    #[default]
    Nvidia,
    /// Superresolución de Intel (sin HDR).
    Intel,
}

/// Extra: `GUID_INTEL_VPE_INTERFACE` de Chromium y VLC.
const GUID_INTEL_VPE: GUID = GUID::from_values(
    0xedd1_d4b9,
    0x8659,
    0x4cbc,
    [0xa4, 0xd6, 0x98, 0x31, 0xa2, 0x16, 0x3a, 0xc3],
);

/// Extra: `struct { UINT function; void* param; }` de la extensión de Intel (16 bytes en 64
/// bits: el puntero va alineado a 8).
#[repr(C)]
struct ExtensionIntel {
    funcion: u32,
    valor: *mut u32,
}
#[cfg(target_pointer_width = "64")]
const _: () = assert!(core::mem::size_of::<ExtensionIntel>() == 16);

/// Funciones y valores de la extensión de Intel (`kIntelVpeFn*` de Chromium).
const INTEL_FN_VERSION: u32 = 0x01;
const INTEL_FN_MODO: u32 = 0x20;
const INTEL_FN_ESCALADO: u32 = 0x37;
const INTEL_VERSION_3: u32 = 0x0003;
const INTEL_MODO_NINGUNO: u32 = 0x0;
const INTEL_MODO_PREPROC: u32 = 0x1;
const INTEL_ESCALADO_NORMAL: u32 = 0x0;
const INTEL_ESCALADO_SUPERRESOLUCION: u32 = 0x2;

/// `NVIDIA_PPE_INTERFACE_GUID` (superresolución) de mpv/VLC/Chromium.
const GUID_VSR: GUID = GUID::from_values(
    0xd43c_e1b3,
    0x1f4b,
    0x48ac,
    [0xba, 0xee, 0xc3, 0xc2, 0x53, 0x75, 0xe6, 0xf7],
);
/// `NVIDIA_TRUE_HDR_INTERFACE_GUID` (RTX Video HDR) de mpv/VLC/Chromium.
const GUID_TRUE_HDR: GUID = GUID::from_values(
    0xfdd6_2bb4,
    0x620b,
    0x4fd7,
    [0x9a, 0xb3, 0x1e, 0x59, 0xd0, 0xd5, 0x44, 0xb3],
);

/// `struct { UINT version; UINT method; UINT enable; }` (en TrueHDR `enable` es el bit 0 de un
/// campo de bits de 32 bits: en MSVC queda igual).
#[repr(C)]
struct Extension {
    version: u32,
    metodo: u32,
    activa: u32,
}
const _: () = assert!(core::mem::size_of::<Extension>() == 12);

/// (versión, método) de cada extensión (Chromium: `kStreamExtensionVersionV1` +
/// `kStreamExtensionMethodSuperResolution`, `kStreamExtensionVersionV4` +
/// `kStreamExtensionMethodTrueHDR`).
const VSR: (u32, u32) = (1, 2);
const TRUE_HDR: (u32, u32) = (4, 3);

/// Lo que el driver dice tener.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Soporte {
    /// RTX Video Super Resolution (o la de Intel).
    pub superresolucion: bool,
    /// RTX Video HDR (SDR → HDR10). Nunca con Intel.
    pub hdr: bool,
    /// Extra: de quién es el driver.
    pub fabricante: Fabricante,
}

/// Formato de la textura de entrada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Formato {
    /// YUV 4:2:0 de 8 bits (lo que decodifica D3D11VA).
    Nv12,
    /// YUV 4:2:0 de 10 bits.
    P010,
    /// YUV 4:2:2 empaquetado (capturadoras sin comprimir).
    Yuy2,
    /// RGB de 8 bits ya convertido.
    Bgra,
}

impl Formato {
    fn dxgi(self) -> DXGI_FORMAT {
        match self {
            Formato::Nv12 => DXGI_FORMAT_NV12,
            Formato::P010 => DXGI_FORMAT_P010,
            Formato::Yuy2 => DXGI_FORMAT_YUY2,
            Formato::Bgra => DXGI_FORMAT_B8G8R8A8_UNORM,
        }
    }
}

/// Colorimetría de la entrada YUV (para RGB no se usa).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Color {
    /// BT.709, 16–235 (HD, lo normal en consolas).
    Bt709Limitado,
    /// BT.709, 0–255.
    Bt709Completo,
    /// BT.601, 16–235 (SD).
    Bt601Limitado,
    /// BT.601, 0–255.
    Bt601Completo,
    /// HDR10: BT.2020, PQ (SMPTE 2084), rango de TV (P010 de un stream HEVC Main10, como el HDR
    /// de la PS5). La salida es HDR10 sin TrueHDR (ya es HDR).
    Bt2020Pq,
}

fn espacio_entrada(formato: Formato, color: Color) -> DXGI_COLOR_SPACE_TYPE {
    if formato == Formato::Bgra {
        return DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709;
    }
    match color {
        Color::Bt709Limitado => DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
        Color::Bt709Completo => DXGI_COLOR_SPACE_YCBCR_FULL_G22_LEFT_P709,
        Color::Bt601Limitado => DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P601,
        Color::Bt601Completo => DXGI_COLOR_SPACE_YCBCR_FULL_G22_LEFT_P601,
        Color::Bt2020Pq => DXGI_COLOR_SPACE_YCBCR_STUDIO_G2084_LEFT_P2020,
    }
}

/// Qué hacer con cada fotograma.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    /// Tamaño de la entrada.
    pub entrada: (u32, u32),
    /// Tamaño de la salida (si es mayor, se amplía).
    pub salida: (u32, u32),
    /// Formato de la entrada.
    pub formato: Formato,
    /// Colorimetría de la entrada YUV.
    pub color: Color,
    /// Pedir la superresolución (solo tiene sentido si la salida es mayor).
    pub superresolucion: bool,
    /// Pedir RTX Video HDR: la salida pasa a ser HDR10 (PQ, BT.2020) en `R10G10B10A2`.
    pub hdr: bool,
}

impl Config {
    /// ¿La salida es HDR10 (`R10G10B10A2`, PQ) o SDR (`B8G8R8A8`)? HDR10 con RTX Video HDR o
    /// con una entrada que ya es HDR ([`Color::Bt2020Pq`]).
    pub fn salida_hdr(&self) -> bool {
        self.hdr || self.color == Color::Bt2020Pq
    }

    /// ¿Hay que pedir la extensión TrueHDR (SDR → HDR)? No si la entrada ya es HDR.
    fn true_hdr(&self) -> bool {
        self.hdr && self.color != Color::Bt2020Pq
    }
}

/// Extra: NVIDIA o Intel; con otra GPU, [`Error::NoEsNvidia`].
fn fabricante(device: *mut c_void) -> Result<Fabricante, Error> {
    // SAFETY: quien llama garantiza que `device` es un ID3D11Device vivo.
    let info = unsafe { adaptador::de_dispositivo(device) }.ok_or(Error::D3d {
        paso: "GetAdapter",
        hr: 0,
    })?;
    match info.fabricante {
        NVIDIA => Ok(Fabricante::Nvidia),
        INTEL => Ok(Fabricante::Intel),
        otro => Err(Error::NoEsNvidia { fabricante: otro }),
    }
}

/// Extra: enciende o apaga la superresolución de Intel en `vp` (los tres pasos de Chromium).
fn intel_superresolucion(
    vctx: &ID3D11VideoContext,
    vp: &ID3D11VideoProcessor,
    si: bool,
) -> Result<(), Error> {
    let mut valor: u32 = 0;
    let mut paso = |funcion: u32, v: u32, salida: bool, nombre: &'static str| {
        valor = v;
        let e = ExtensionIntel {
            funcion,
            valor: &mut valor,
        };
        let tam = core::mem::size_of::<ExtensionIntel>() as u32;
        let datos: *const c_void = (&e as *const ExtensionIntel).cast();
        // SAFETY: estructura propia en la pila; su puntero apunta a `valor`, que vive más que la
        // llamada. El driver solo lee.
        let hr = unsafe {
            if salida {
                vctx.VideoProcessorSetOutputExtension(vp, &GUID_INTEL_VPE, tam, datos)
            } else {
                vctx.VideoProcessorSetStreamExtension(vp, 0, &GUID_INTEL_VPE, tam, datos)
            }
        };
        if hr < 0 {
            return Err(Error::D3d { paso: nombre, hr });
        }
        Ok(())
    };
    paso(INTEL_FN_VERSION, INTEL_VERSION_3, true, "Intel VPE version")?;
    let modo = if si { INTEL_MODO_PREPROC } else { INTEL_MODO_NINGUNO };
    paso(INTEL_FN_MODO, modo, true, "Intel VPE mode")?;
    let escalado = if si {
        INTEL_ESCALADO_SUPERRESOLUCION
    } else {
        INTEL_ESCALADO_NORMAL
    };
    paso(INTEL_FN_ESCALADO, escalado, false, "Intel VPE scaling")
}

fn dispositivo(device: *mut c_void) -> Result<ID3D11Device, Error> {
    // SAFETY: quien llama garantiza que `device` es un ID3D11Device vivo; se toma una referencia.
    unsafe { ID3D11Device::from_raw_borrowed(&device) }
        .cloned()
        .ok_or(Error::D3d {
            paso: "null ID3D11Device",
            hr: 0,
        })
}

fn crear_procesador(
    vdev: &ID3D11VideoDevice,
    entrada: (u32, u32),
    salida: (u32, u32),
) -> Result<(ID3D11VideoProcessorEnumerator, ID3D11VideoProcessor), Error> {
    let desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
        InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
        InputFrameRate: DXGI_RATIONAL {
            Numerator: 60,
            Denominator: 1,
        },
        InputWidth: entrada.0,
        InputHeight: entrada.1,
        OutputFrameRate: DXGI_RATIONAL {
            Numerator: 60,
            Denominator: 1,
        },
        OutputWidth: salida.0,
        OutputHeight: salida.1,
        Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
    };
    // SAFETY: descripción válida en la pila durante la llamada.
    unsafe {
        let en = vdev
            .CreateVideoProcessorEnumerator(&desc)
            .map_err(Error::d3d("CreateVideoProcessorEnumerator"))?;
        let vp = vdev
            .CreateVideoProcessor(&en, 0)
            .map_err(Error::d3d("CreateVideoProcessor"))?;
        Ok((en, vp))
    }
}

/// ¿Qué tiene el driver? Crea un procesador de prueba 1280×720 → 1920×1080 y consulta las dos
/// extensiones (como VLC). En una GPU que no es NVIDIA ni Intel devuelve [`Error::NoEsNvidia`].
///
/// Extra: en Intel no hay consulta; se enciende la extensión en el procesador de prueba y vale
/// si el driver la acepta. Si actúa de verdad lo dice [`superresolucion_actua`].
///
/// # Safety
/// `device` debe ser un `ID3D11Device` vivo. Usa el contexto inmediato solo para consultar.
pub unsafe fn soporte(device: *mut c_void) -> Result<Soporte, Error> {
    let fab = fabricante(device)?;
    let dev = dispositivo(device)?;
    let vdev: ID3D11VideoDevice = dev.cast().map_err(Error::d3d("ID3D11VideoDevice"))?;
    // SAFETY: dispositivo vivo; el contexto inmediato es suyo.
    let ctx = unsafe { dev.GetImmediateContext() }.map_err(Error::d3d("GetImmediateContext"))?;
    let vctx: ID3D11VideoContext = ctx.cast().map_err(Error::d3d("ID3D11VideoContext"))?;
    let (_en, vp) = crear_procesador(&vdev, (1280, 720), (1920, 1080))?;
    if fab == Fabricante::Intel {
        let r = intel_superresolucion(&vctx, &vp, true);
        if let Err(e) = &r {
            tracing::info!("Intel super resolution: the driver rejects it: {e}");
        }
        return Ok(Soporte {
            superresolucion: r.is_ok(),
            hdr: false,
            fabricante: fab,
        });
    }
    let consultar = |guid: &GUID| -> bool {
        let mut v: u32 = 0;
        // SAFETY: búfer de 4 bytes propio; el runtime solo falla si el tamaño es malo
        // (Chromium) y el driver escribe 1 si tiene la extensión.
        let hr = unsafe {
            vctx.VideoProcessorGetStreamExtension(&vp, 0, guid, 4, (&mut v as *mut u32).cast())
        };
        hr >= 0 && v != 0
    };
    Ok(Soporte {
        superresolucion: consultar(&GUID_VSR),
        hdr: consultar(&GUID_TRUE_HDR),
        fabricante: fab,
    })
}

/// Un procesador de video con RTX Video para un par de tamaños y una entrada. La salida es una
/// textura propia del tamaño pedido (BGRA8 en SDR, `R10G10B10A2` PQ en HDR) que se puede leer
/// en un shader ([`RtxVideo::textura_salida`]).
pub struct RtxVideo {
    vctx: ID3D11VideoContext,
    vdev: ID3D11VideoDevice,
    en: ID3D11VideoProcessorEnumerator,
    vp: ID3D11VideoProcessor,
    cfg: Config,
    salida: ID3D11Texture2D,
    vista_salida: ID3D11VideoProcessorOutputView,
    /// Vistas de entrada ya creadas (textura, índice del arreglo, vista). La textura guardada
    /// mantiene viva su dirección, así que compararla por puntero es seguro.
    entradas: Vec<(ID3D11Texture2D, u32, ID3D11VideoProcessorInputView)>,
    vsr_activa: bool,
    /// Extra: qué extensión se usa.
    fabricante: Fabricante,
}

/// Cuántas vistas de entrada se guardan (texturas que rotan: superficies del decodificador,
/// imágenes por turnos del visor).
const MAX_ENTRADAS: usize = 24;

impl RtxVideo {
    /// Prepara el procesador.
    ///
    /// # Safety
    /// `device` debe ser un `ID3D11Device` vivo de una NVIDIA o una Intel. [`RtxVideo::procesar`]
    /// usa su contexto inmediato: hay que llamarlo desde el hilo que dibuja (o con el dispositivo
    /// protegido con `ID3D11Multithread`).
    pub unsafe fn nuevo(device: *mut c_void, cfg: Config) -> Result<RtxVideo, Error> {
        let fabricante = fabricante(device)?;
        if fabricante == Fabricante::Intel && cfg.true_hdr() {
            return Err(Error::SinExtension("RTX Video HDR"));
        }
        let (w, h) = cfg.entrada;
        let (ow, oh) = cfg.salida;
        if w < 16 || h < 16 || ow < 16 || oh < 16 {
            return Err(Error::Formato(format!("{w}×{h} → {ow}×{oh}")));
        }
        let dev = dispositivo(device)?;
        let vdev: ID3D11VideoDevice = dev.cast().map_err(Error::d3d("ID3D11VideoDevice"))?;
        // SAFETY: dispositivo vivo.
        let ctx: ID3D11DeviceContext =
            unsafe { dev.GetImmediateContext() }.map_err(Error::d3d("GetImmediateContext"))?;
        let vctx: ID3D11VideoContext = ctx.cast().map_err(Error::d3d("ID3D11VideoContext"))?;
        let vctx1: ID3D11VideoContext1 = ctx.cast().map_err(Error::d3d("ID3D11VideoContext1"))?;
        let (en, vp) = crear_procesador(&vdev, cfg.entrada, cfg.salida)?;

        let formato_salida = if cfg.salida_hdr() {
            DXGI_FORMAT_R10G10B10A2_UNORM
        } else {
            DXGI_FORMAT_B8G8R8A8_UNORM
        };
        let espacio_in = espacio_entrada(cfg.formato, cfg.color);
        let espacio_out = if cfg.salida_hdr() {
            DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020
        } else {
            DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709
        };
        // SAFETY: consultas sobre el enumerador recién creado.
        unsafe {
            let fin = en
                .CheckVideoProcessorFormat(cfg.formato.dxgi())
                .unwrap_or(0);
            let fout = en.CheckVideoProcessorFormat(formato_salida).unwrap_or(0);
            if fin & D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_INPUT.0 as u32 == 0
                || fout & D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_OUTPUT.0 as u32 == 0
            {
                return Err(Error::Formato(format!(
                    "{:?} → {}",
                    cfg.formato,
                    if cfg.salida_hdr() {
                        "R10G10B10A2"
                    } else {
                        "BGRA8"
                    }
                )));
            }
            // Con RTX Video HDR el procesador no anuncia la conversión a PQ (la hace la
            // extensión, no el procesador): Chromium y mpv tampoco la exigen.
            if cfg.true_hdr() {
            } else if let Ok(en1) = en.cast::<ID3D11VideoProcessorEnumerator1>() {
                let ok = en1
                    .CheckVideoProcessorFormatConversion(
                        cfg.formato.dxgi(),
                        espacio_in,
                        formato_salida,
                        espacio_out,
                    )
                    .map(|b| b.as_bool())
                    .unwrap_or(false);
                if !ok {
                    return Err(Error::Formato(format!(
                        "conversion {:?}/{} → {}",
                        cfg.formato, espacio_in.0, espacio_out.0
                    )));
                }
            }
        }

        let salida = crear_textura(&dev, cfg.salida, formato_salida)?;
        let desc_salida = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
            },
        };
        let mut vista_salida = None;
        // SAFETY: textura propia del mismo dispositivo, con D3D11_BIND_RENDER_TARGET.
        unsafe {
            vdev.CreateVideoProcessorOutputView(
                &salida,
                &en,
                &desc_salida,
                Some(&mut vista_salida),
            )
            .map_err(Error::d3d("CreateVideoProcessorOutputView"))?;
        }
        let vista_salida = vista_salida.ok_or(Error::D3d {
            paso: "CreateVideoProcessorOutputView",
            hr: 0,
        })?;

        let todo_in = RECT {
            left: 0,
            top: 0,
            right: w as i32,
            bottom: h as i32,
        };
        let todo_out = RECT {
            left: 0,
            top: 0,
            right: ow as i32,
            bottom: oh as i32,
        };
        // SAFETY: procesador propio; rectángulos en la pila durante cada llamada.
        unsafe {
            vctx.VideoProcessorSetStreamFrameFormat(&vp, 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
            // Sin los «arreglos» automáticos del driver (contraste, ruido...): solo lo pedido.
            vctx.VideoProcessorSetStreamAutoProcessingMode(&vp, 0, false);
            vctx.VideoProcessorSetStreamSourceRect(&vp, 0, true, Some(&todo_in));
            vctx.VideoProcessorSetStreamDestRect(&vp, 0, true, Some(&todo_out));
            vctx.VideoProcessorSetOutputTargetRect(&vp, true, Some(&todo_out));
            vctx1.VideoProcessorSetStreamColorSpace1(&vp, 0, espacio_in);
            vctx1.VideoProcessorSetOutputColorSpace1(&vp, espacio_out);
        }

        let mut r = RtxVideo {
            vctx,
            vdev,
            en,
            vp,
            cfg,
            salida,
            vista_salida,
            entradas: Vec::new(),
            vsr_activa: false,
            fabricante,
        };
        if cfg.true_hdr() {
            r.extension(&GUID_TRUE_HDR, TRUE_HDR, true, "RTX Video HDR")?;
        }
        let amplia = ow > w || oh > h;
        r.poner_superresolucion(cfg.superresolucion && amplia)?;
        Ok(r)
    }

    fn extension(
        &self,
        guid: &GUID,
        (version, metodo): (u32, u32),
        si: bool,
        nombre: &'static str,
    ) -> Result<(), Error> {
        let e = Extension {
            version,
            metodo,
            activa: u32::from(si),
        };
        // SAFETY: estructura propia de 12 bytes en la pila durante la llamada.
        let hr = unsafe {
            self.vctx.VideoProcessorSetStreamExtension(
                &self.vp,
                0,
                guid,
                core::mem::size_of::<Extension>() as u32,
                (&e as *const Extension).cast(),
            )
        };
        if hr < 0 {
            return Err(Error::SinExtension(nombre));
        }
        Ok(())
    }

    /// Enciende o apaga la superresolución sin rehacer el procesador.
    pub fn poner_superresolucion(&mut self, si: bool) -> Result<(), Error> {
        if si == self.vsr_activa {
            return Ok(());
        }
        match self.fabricante {
            Fabricante::Nvidia => self.extension(&GUID_VSR, VSR, si, "RTX Video Super Resolution")?,
            Fabricante::Intel => intel_superresolucion(&self.vctx, &self.vp, si)?,
        }
        self.vsr_activa = si;
        Ok(())
    }

    /// Extra: de quién es el driver (qué superresolución se usa).
    pub fn fabricante(&self) -> Fabricante {
        self.fabricante
    }

    /// ¿Se le pidió la superresolución al driver para este procesador?
    pub fn superresolucion(&self) -> bool {
        self.vsr_activa
    }

    /// La configuración con la que se creó.
    pub fn config(&self) -> Config {
        self.cfg
    }

    /// La textura de salida (`ID3D11Texture2D`, prestada: vive lo que `self`).
    pub fn textura_salida(&self) -> *mut c_void {
        self.salida.as_raw()
    }

    /// Procesa un fotograma: `entrada` (subrecurso `indice` de un arreglo de texturas, 0 si no
    /// lo es) → [`RtxVideo::textura_salida`]. El trabajo queda encolado en el contexto
    /// inmediato, así que la salida se puede usar enseguida.
    ///
    /// La textura de entrada tiene que haberse creado con `D3D11_BIND_DECODER` (como las del
    /// decodificador D3D11VA) o `D3D11_BIND_RENDER_TARGET`: con solo `D3D11_BIND_SHADER_RESOURCE`
    /// el driver rechaza la vista (`E_INVALIDARG`, comprobado en una RTX 5070 Ti).
    ///
    /// # Safety
    /// `entrada` debe ser un `ID3D11Texture2D` vivo del mismo dispositivo, del formato y tamaño
    /// de la configuración. Desde el hilo que usa el contexto inmediato.
    pub unsafe fn procesar(&mut self, entrada: *mut c_void, indice: u32) -> Result<(), Error> {
        // SAFETY: lo garantiza quien llama; se toma prestada.
        let tex = unsafe { ID3D11Texture2D::from_raw_borrowed(&entrada) }.ok_or(Error::D3d {
            paso: "null input texture",
            hr: 0,
        })?;
        let vista = match self
            .entradas
            .iter()
            .find(|(t, i, _)| t.as_raw() == entrada && *i == indice)
        {
            Some((_, _, v)) => v.clone(),
            None => {
                let desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                    FourCC: 0,
                    ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_VPIV {
                            MipSlice: 0,
                            ArraySlice: indice,
                        },
                    },
                };
                let mut v = None;
                // SAFETY: textura viva del mismo dispositivo; descripción en la pila.
                unsafe {
                    self.vdev
                        .CreateVideoProcessorInputView(tex, &self.en, &desc, Some(&mut v))
                        .map_err(Error::d3d("CreateVideoProcessorInputView"))?;
                }
                let v = v.ok_or(Error::D3d {
                    paso: "CreateVideoProcessorInputView",
                    hr: 0,
                })?;
                if self.entradas.len() >= MAX_ENTRADAS {
                    self.entradas.remove(0);
                }
                self.entradas.push((tex.clone(), indice, v.clone()));
                v
            }
        };
        let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
            Enable: true.into(),
            pInputSurface: ManuallyDrop::new(Some(vista)),
            ..Default::default()
        };
        // SAFETY: procesador, vista de salida y stream propios y vivos durante la llamada.
        let r = unsafe {
            self.vctx.VideoProcessorBlt(
                &self.vp,
                &self.vista_salida,
                0,
                core::slice::from_ref(&stream),
            )
        };
        // SAFETY: la referencia de la vista que se puso en el stream se suelta una sola vez.
        unsafe { ManuallyDrop::drop(&mut stream.pInputSurface) };
        r.map_err(Error::d3d("VideoProcessorBlt"))
    }

    /// Olvida las vistas de entrada (por ejemplo si se rehízo el grupo de texturas).
    pub fn olvidar_entradas(&mut self) {
        self.entradas.clear();
    }
}

/// ¿El driver aplica de verdad la superresolución? La llamada se acepta aunque el usuario la
/// haya apagado en la NVIDIA App (*System → Video → RTX Video Enhancement*), y no hay forma de
/// leer ese ajuste: se procesa la misma imagen con detalle fino con y sin la extensión y se
/// comparan. `Ok(false)` = el driver no la aplicó: apagada en la NVIDIA App, o la estaba usando
/// otro programa (el driver la aplica a un solo video a la vez: con Axolot transmitiendo con VSR,
/// la prueba en otro proceso no la recibe).
///
/// Extra: con Intel es la única forma de saber si la tiene (el driver acepta la extensión aunque
/// la GPU no la haga).
///
/// # Safety
/// `device` debe ser un `ID3D11Device` vivo de una NVIDIA o una Intel; usa su contexto inmediato.
pub unsafe fn superresolucion_actua(device: *mut c_void) -> Result<bool, Error> {
    // SAFETY: lo garantiza quien llama.
    unsafe { actua_con(device, (640, 360)) }
}

/// Tamaños de video que se prueban en [`superresolucion_hasta`], de mayor a menor (los del
/// Remote Play y de las capturadoras).
const ESCALERA: [(u32, u32); 4] = [(1920, 1080), (1280, 720), (960, 540), (640, 360)];

/// Extra: el video más grande (de 1080p, 720p, 540p y 360p, ampliado al doble) al que el driver
/// le aplica de verdad la superresolución, o `None` si a ninguno. Para Intel: en una integrada
/// Arrow Lake (driver 32.0.101.9033) solo actúa con entradas de hasta 960×540 —con 720×576 o
/// 1280×720 la imagen sale idéntica—, y en otras GPU el corte puede ser distinto.
///
/// # Safety
/// Como [`superresolucion_actua`].
pub unsafe fn superresolucion_hasta(device: *mut c_void) -> Result<Option<(u32, u32)>, Error> {
    for t in ESCALERA {
        // SAFETY: lo garantiza quien llama.
        if unsafe { actua_con(device, t) }? {
            return Ok(Some(t));
        }
    }
    Ok(None)
}

/// ¿Cambia la imagen al ampliar al doble un video de `(w, h)` con y sin la superresolución?
///
/// # Safety
/// Como [`superresolucion_actua`].
unsafe fn actua_con(device: *mut c_void, (w, h): (u32, u32)) -> Result<bool, Error> {
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_BIND_DECODER, D3D11_CPU_ACCESS_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ,
        D3D11_SUBRESOURCE_DATA, D3D11_USAGE_STAGING,
    };
    let dev = dispositivo(device)?;
    // SAFETY: dispositivo vivo.
    let ctx = unsafe { dev.GetImmediateContext() }.map_err(Error::d3d("GetImmediateContext"))?;
    // Placa de zonas: anillos cada vez más finos (detalle de todas las frecuencias), la misma
    // figura en cualquier tamaño.
    let k = 0.004 * (640.0 / w as f32).powi(2);
    let mut datos = vec![128u8; (w * h * 3 / 2) as usize];
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (x as f32 - cx, y as f32 - cy);
            datos[(y * w + x) as usize] = (128.0 + 90.0 * ((dx * dx + dy * dy) * k).sin()) as u8;
        }
    }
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
        BindFlags: (D3D11_BIND_DECODER.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let ini = D3D11_SUBRESOURCE_DATA {
        pSysMem: datos.as_ptr().cast(),
        SysMemPitch: w,
        SysMemSlicePitch: 0,
    };
    let mut entrada = None;
    // SAFETY: datos NV12 de w×h vivos durante la llamada.
    unsafe { dev.CreateTexture2D(&desc, Some(&ini), Some(&mut entrada)) }
        .map_err(Error::d3d("CreateTexture2D"))?;
    let entrada = entrada.ok_or(Error::D3d {
        paso: "CreateTexture2D",
        hr: 0,
    })?;
    let mut salidas: Vec<Vec<u8>> = Vec::new();
    for vsr in [false, true] {
        let cfg = Config {
            entrada: (w, h),
            salida: (w * 2, h * 2),
            formato: Formato::Nv12,
            color: Color::Bt709Limitado,
            superresolucion: vsr,
            hdr: false,
        };
        // SAFETY: lo garantiza quien llama.
        let mut r = unsafe { RtxVideo::nuevo(device, cfg) }?;
        // Dos pasadas: la primera carga el modelo del driver.
        for _ in 0..2 {
            // SAFETY: entrada NV12 propia del tamaño de la configuración.
            unsafe { r.procesar(entrada.as_raw(), 0) }?;
        }
        let mut d = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: lectura estándar por una textura de copia.
        unsafe {
            r.salida.GetDesc(&mut d);
            d.Usage = D3D11_USAGE_STAGING;
            d.BindFlags = 0;
            d.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut s = None;
            dev.CreateTexture2D(&d, None, Some(&mut s))
                .map_err(Error::d3d("CreateTexture2D (readback)"))?;
            let s = s.ok_or(Error::D3d {
                paso: "CreateTexture2D (readback)",
                hr: 0,
            })?;
            ctx.CopyResource(&s, &r.salida);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            ctx.Map(&s, 0, D3D11_MAP_READ, 0, Some(&mut m))
                .map_err(Error::d3d("Map"))?;
            let mut v = Vec::with_capacity((d.Width * d.Height * 4) as usize);
            for y in 0..d.Height as usize {
                v.extend_from_slice(core::slice::from_raw_parts(
                    m.pData.cast::<u8>().add(m.RowPitch as usize * y),
                    d.Width as usize * 4,
                ));
            }
            ctx.Unmap(&s, 0);
            salidas.push(v);
        }
    }
    let dif: u64 = salidas[0]
        .iter()
        .zip(&salidas[1])
        .map(|(a, b)| u64::from(a.abs_diff(*b)))
        .sum();
    let media = dif as f64 / salidas[0].len().max(1) as f64;
    tracing::info!(
        "Driver super resolution: {w}×{h} → 2x, difference with and without it {media:.2} levels"
    );
    Ok(media > 0.3)
}

fn crear_textura(
    dev: &ID3D11Device,
    (w, h): (u32, u32),
    formato: DXGI_FORMAT,
) -> Result<ID3D11Texture2D, Error> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Format: formato,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let mut t = None;
    // SAFETY: descripción válida en la pila.
    unsafe {
        dev.CreateTexture2D(&desc, None, Some(&mut t))
            .map_err(Error::d3d("CreateTexture2D"))?;
    }
    t.ok_or(Error::D3d {
        paso: "CreateTexture2D",
        hr: 0,
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn espacios_de_color() {
        assert_eq!(
            espacio_entrada(Formato::Nv12, Color::Bt709Limitado),
            DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709
        );
        assert_eq!(
            espacio_entrada(Formato::Yuy2, Color::Bt601Completo),
            DXGI_COLOR_SPACE_YCBCR_FULL_G22_LEFT_P601
        );
        // RGB no lleva matriz YUV.
        assert_eq!(
            espacio_entrada(Formato::Bgra, Color::Bt601Limitado),
            DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709
        );
    }

    #[test]
    fn guids_como_mpv() {
        assert_eq!(
            format!("{GUID_VSR:?}").to_uppercase(),
            "D43CE1B3-1F4B-48AC-BAEE-C3C25375E6F7"
        );
        assert_eq!(
            format!("{GUID_TRUE_HDR:?}").to_uppercase(),
            "FDD62BB4-620B-4FD7-9AB3-1E59D0D544B3"
        );
    }
}
