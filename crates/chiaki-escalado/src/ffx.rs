// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: módulo nuevo de Axolot.
//
// Las estructuras y constantes de este archivo transcriben a Rust las cabeceras públicas de la
// API de AMD FSR (`ffx_api.h`, `ffx_api_types.h`, `dx12/ffx_api_dx12.h`, `ffx_upscale.h`,
// `ffx_framegeneration.h` y `dx12/ffx_api_framegeneration_dx12.h` del FidelityFX SDK v2.4.0), que
// AMD publica con licencia MIT:
//
//   Copyright (C) 2026 Advanced Micro Devices, Inc.
//
//   Permission is hereby granted, free of charge, to any person obtaining a copy of this
//   software and associated documentation files (the "Software"), to deal in the Software
//   without restriction, including without limitation the rights to use, copy, modify, merge,
//   publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons
//   to whom the Software is furnished to do so, subject to the following conditions:
//
//   The above copyright notice and this permission notice shall be included in all copies or
//   substantial portions of the Software.
//
//   THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED,
//   INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR
//   PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE
//   FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
//   OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
//   DEALINGS IN THE SOFTWARE.
//
//! API de AMD FSR (antes «FidelityFX API»): cinco funciones de C con descriptores encadenados
//! (`ffxCreateContext`, `ffxDestroyContext`, `ffxConfigure`, `ffxQuery`, `ffxDispatch`).
//!
//! La biblioteca **no se redistribuye**: se carga la que instala el driver AMD en
//! `System32\amd_fidelityfx_dx12.dll` (firmada por Microsoft como parte del driver, igual que
//! `amfrt64.dll` de AMF), que trae FSR 3.1 y el «proveedor externo» por el que el driver ofrece
//! versiones más nuevas (FSR 4 en RDNA4). Si no está (otra GPU, driver viejo), FSR no se ofrece.
//! Ver `docs/ESCALADO.md` (licencias).

use core::ffi::{c_char, c_void};
use std::ffi::CStr;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

// --- Tipos de la API ---------------------------------------------------------------------------

/// `ffxApiHeader`: encabezado de todos los descriptores.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Cabecera {
    pub tipo: u64,
    pub siguiente: *mut Cabecera,
}

impl Cabecera {
    pub const fn de(tipo: u64) -> Cabecera {
        Cabecera {
            tipo,
            siguiente: core::ptr::null_mut(),
        }
    }
}

/// `FfxApiDimensions2D`.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Dimensiones {
    pub ancho: u32,
    pub alto: u32,
}

/// `FfxApiFloatCoords2D`.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Coordenadas {
    pub x: f32,
    pub y: f32,
}

/// `FfxApiResourceDescription` (las uniones de C son todas `uint32_t`).
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct DescripcionRecurso {
    pub tipo: u32,
    pub formato: u32,
    pub ancho: u32,
    pub alto: u32,
    pub profundidad: u32,
    pub mips: u32,
    pub banderas: u32,
    pub uso: u32,
}

/// `FfxApiResource`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Recurso {
    pub recurso: *mut c_void,
    pub descripcion: DescripcionRecurso,
    pub estado: u32,
}

impl Default for Recurso {
    fn default() -> Recurso {
        Recurso {
            recurso: core::ptr::null_mut(),
            descripcion: DescripcionRecurso::default(),
            estado: 0,
        }
    }
}

/// `FfxApiEffectMemoryUsage`.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct MemoriaEfecto {
    pub total: u64,
    pub reutilizable: u64,
}

/// `ffxApiMessage`: `void (*)(uint32_t type, const wchar_t* message)`.
pub type Mensaje = Option<unsafe extern "C" fn(tipo: u32, texto: *const u16)>;

/// `ffxCreateBackendDX12Desc`.
#[repr(C)]
pub struct BackendDx12 {
    pub cabecera: Cabecera,
    pub dispositivo: *mut c_void,
}

/// `ffxCreateContextDescUpscale`.
#[repr(C)]
pub struct CrearEscalado {
    pub cabecera: Cabecera,
    pub banderas: u32,
    pub max_render: Dimensiones,
    pub max_salida: Dimensiones,
    pub mensaje: Mensaje,
}

/// `ffxCreateContextDescUpscaleVersion`.
#[repr(C)]
pub struct VersionApiEscalado {
    pub cabecera: Cabecera,
    pub version: u32,
}

/// `ffxDispatchDescUpscale`.
#[repr(C)]
pub struct DespachoEscalado {
    pub cabecera: Cabecera,
    pub lista: *mut c_void,
    pub color: Recurso,
    pub profundidad: Recurso,
    pub vectores: Recurso,
    pub exposicion: Recurso,
    pub reactiva: Recurso,
    pub transparencia: Recurso,
    pub salida: Recurso,
    pub jitter: Coordenadas,
    pub escala_vectores: Coordenadas,
    pub tam_render: Dimensiones,
    pub tam_salida: Dimensiones,
    pub afilar: bool,
    pub nitidez: f32,
    pub delta_ms: f32,
    pub pre_exposicion: f32,
    pub reiniciar: bool,
    pub cerca: f32,
    pub lejos: f32,
    pub fov_vertical: f32,
    pub metros_por_unidad: f32,
    pub banderas: u32,
}

/// `ffxQueryDescGetVersions`.
#[repr(C)]
pub struct ConsultaVersiones {
    pub cabecera: Cabecera,
    pub tipo_creacion: u64,
    pub dispositivo: *mut c_void,
    pub cantidad: *mut u64,
    pub ids: *mut u64,
    pub nombres: *mut *const c_char,
}

/// `ffxOverrideVersion`.
#[repr(C)]
pub struct ForzarVersion {
    pub cabecera: Cabecera,
    pub id: u64,
}

/// `ffxQueryGetProviderVersion`.
#[repr(C)]
pub struct ConsultaProveedor {
    pub cabecera: Cabecera,
    pub id: u64,
    pub nombre: *const c_char,
}

/// `ffxQueryDescUpscaleGetGPUMemoryUsage`.
#[repr(C)]
pub struct ConsultaMemoria {
    pub cabecera: Cabecera,
    pub memoria: *mut MemoriaEfecto,
}

// --- Generación de cuadros (`ffx_framegeneration.h`, `dx12/ffx_api_framegeneration_dx12.h`) ---

/// `FfxApiRect2D`.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Rectangulo {
    pub izquierda: i32,
    pub arriba: i32,
    pub ancho: i32,
    pub alto: i32,
}

/// `ffxCreateContextDescFrameGeneration`.
#[repr(C)]
pub struct CrearGeneracion {
    pub cabecera: Cabecera,
    pub banderas: u32,
    pub tam_pantalla: Dimensiones,
    pub max_render: Dimensiones,
    pub formato_buffer: u32,
}

/// `ffxCreateContextDescFrameGenerationVersion` y
/// `ffxCreateContextDescFrameGenerationSwapChainVersionDX12` (misma forma).
#[repr(C)]
pub struct VersionApi {
    pub cabecera: Cabecera,
    pub version: u32,
}

/// `FfxApiPresentCallbackFunc`.
pub type LlamadaPresentar =
    Option<unsafe extern "C" fn(params: *mut LlamadaPresentarDesc, usuario: *mut c_void) -> u32>;
/// `FfxApiFrameGenerationDispatchFunc`.
pub type LlamadaGenerar =
    Option<unsafe extern "C" fn(params: *mut DespachoGeneracion, usuario: *mut c_void) -> u32>;

/// `ffxConfigureDescFrameGeneration`.
#[repr(C)]
pub struct ConfigurarGeneracion {
    pub cabecera: Cabecera,
    pub swapchain: *mut c_void,
    pub al_presentar: LlamadaPresentar,
    pub al_presentar_usuario: *mut c_void,
    pub al_generar: LlamadaGenerar,
    pub al_generar_usuario: *mut c_void,
    pub habilitada: bool,
    pub asincrona: bool,
    pub sin_hud: Recurso,
    pub banderas: u32,
    pub solo_generados: bool,
    pub rectangulo: Rectangulo,
    pub id_cuadro: u64,
}

/// `ffxDispatchDescFrameGenerationPrepareV2`.
#[repr(C)]
pub struct PrepararGeneracion {
    pub cabecera: Cabecera,
    pub id_cuadro: u64,
    pub banderas: u32,
    pub lista: *mut c_void,
    pub tam_render: Dimensiones,
    pub jitter: Coordenadas,
    pub escala_vectores: Coordenadas,
    pub delta_ms: f32,
    pub reiniciar: bool,
    pub cerca: f32,
    pub lejos: f32,
    pub fov_vertical: f32,
    pub metros_por_unidad: f32,
    pub profundidad: Recurso,
    pub vectores: Recurso,
    pub camara_posicion: [f32; 3],
    pub camara_arriba: [f32; 3],
    pub camara_derecha: [f32; 3],
    pub camara_adelante: [f32; 3],
}

/// `ffxDispatchDescFrameGeneration`.
#[repr(C)]
pub struct DespachoGeneracion {
    pub cabecera: Cabecera,
    pub lista: *mut c_void,
    pub color: Recurso,
    pub salidas: [Recurso; 4],
    pub cuantos: u32,
    pub reiniciar: bool,
    pub transferencia: u32,
    pub luminancia: [f32; 2],
    pub rectangulo: Rectangulo,
    pub id_cuadro: u64,
}

/// `ffxCallbackDescFrameGenerationPresent`.
#[repr(C)]
pub struct LlamadaPresentarDesc {
    pub cabecera: Cabecera,
    pub dispositivo: *mut c_void,
    pub lista: *mut c_void,
    pub buffer_actual: Recurso,
    pub interfaz: Recurso,
    pub salida: Recurso,
    pub generado: bool,
    pub id_cuadro: u64,
}

/// `ffxQueryDescFrameGenerationGetGPUMemoryUsage` y
/// `ffxQueryFrameGenerationSwapChainGetGPUMemoryUsageDX12` (misma forma).
pub type ConsultaMemoriaGeneracion = ConsultaMemoria;

/// `ffxCreateContextDescFrameGenerationSwapChainForHwndDX12`.
#[repr(C)]
pub struct CrearSwapchainHwnd {
    pub cabecera: Cabecera,
    /// `IDXGISwapChain4**`: sale la swapchain de FSR.
    pub swapchain: *mut *mut c_void,
    pub hwnd: *mut c_void,
    /// `DXGI_SWAP_CHAIN_DESC1*`.
    pub desc: *const c_void,
    /// `DXGI_SWAP_CHAIN_FULLSCREEN_DESC*` (nulo: ventana).
    pub pantalla_completa: *const c_void,
    /// `IDXGIFactory*`.
    pub fabrica: *mut c_void,
    /// `ID3D12CommandQueue*`.
    pub cola: *mut c_void,
}

/// `ffxConfigureDescFrameGenerationSwapChainRegisterUiResourceDX12`.
#[repr(C)]
pub struct RegistrarInterfaz {
    pub cabecera: Cabecera,
    pub interfaz: Recurso,
    pub banderas: u32,
}

/// `ffxConfigureDescFrameGenerationSwapChainKeyValueDX12`.
#[repr(C)]
pub struct ClaveValorSwapchain {
    pub cabecera: Cabecera,
    pub clave: u64,
    pub numero: u64,
    pub puntero: *mut c_void,
}

// --- Constantes ---------------------------------------------------------------------------------

pub const OK: u32 = 0;

pub const TIPO_CONSULTA_VERSIONES: u64 = 4;
pub const TIPO_FORZAR_VERSION: u64 = 5;
pub const TIPO_CONSULTA_PROVEEDOR: u64 = 6;
/// `FFX_API_MAKE_BACKEND_SUB_ID(FFX_API_BACKEND_ID_DX12, 0x02)`.
pub const TIPO_BACKEND_DX12: u64 = 0x0000_0002;
/// `FFX_API_EFFECT_ID_UPSCALE` + subtipos.
pub const TIPO_CREAR_ESCALADO: u64 = 0x0001_0000;
pub const TIPO_DESPACHO_ESCALADO: u64 = 0x0001_0001;
pub const TIPO_CONSULTA_MEMORIA: u64 = 0x0001_0008;
pub const TIPO_VERSION_API_ESCALADO: u64 = 0x0001_000b;

/// `FFX_API_EFFECT_ID_FRAMEGENERATION` + subtipos (`ffx_framegeneration.h`).
pub const TIPO_CREAR_GENERACION: u64 = 0x0002_0001;
pub const TIPO_CONFIGURAR_GENERACION: u64 = 0x0002_0002;
pub const TIPO_DESPACHO_GENERACION: u64 = 0x0002_0003;
pub const TIPO_LLAMADA_PRESENTAR: u64 = 0x0002_0005;
pub const TIPO_CONSULTA_MEMORIA_GENERACION: u64 = 0x0002_0007;
pub const TIPO_PREPARAR_GENERACION: u64 = 0x0002_000c;
pub const TIPO_VERSION_API_GENERACION: u64 = 0x0002_000e;
/// `FFX_API_EFFECT_ID_FRAMEGENERATIONSWAPCHAIN` + subtipos de D3D12
/// (`dx12/ffx_api_framegeneration_dx12.h`).
pub const TIPO_REGISTRAR_INTERFAZ: u64 = 0x0003_0002;
pub const TIPO_CREAR_SWAPCHAIN_HWND: u64 = 0x0003_0006;
pub const TIPO_ESPERAR_PRESENTACIONES: u64 = 0x0003_0007;
pub const TIPO_CLAVE_VALOR_SWAPCHAIN: u64 = 0x0003_0008;
pub const TIPO_CONSULTA_MEMORIA_SWAPCHAIN: u64 = 0x0003_0009;
pub const TIPO_VERSION_API_SWAPCHAIN: u64 = 0x0003_000b;

/// `FFX_FRAMEGENERATION_MAKE_VERSION(4, 0, 2)`.
pub const VERSION_API_GENERACION: u32 = 4 << 22 | 2;
/// `FFX_FRAMEGENERATION_SWAPCHAIN_DX12_MAKE_VERSION(4, 0, 0)`.
pub const VERSION_API_SWAPCHAIN: u32 = 4 << 22;

// FfxApiCreateContextFramegenerationFlags.
pub const GENERACION_PROFUNDIDAD_INVERTIDA: u32 = 1 << 3;
pub const GENERACION_PROFUNDIDAD_INFINITA: u32 = 1 << 4;
pub const GENERACION_HDR: u32 = 1 << 5;
// FfxApiDispatchFramegenerationFlags.
/// `FFX_FRAMEGENERATION_FLAG_NO_SWAPCHAIN_CONTEXT_NOTIFY`: solo interpola, sin tocar la
/// swapchain (para generar a mano en una textura propia).
pub const GENERACION_SIN_SWAPCHAIN: u32 = 1 << 3;
// FfxApiUiCompositionFlags.
pub const INTERFAZ_ALFA_PREMULTIPLICADO: u32 = 1 << 0;
pub const INTERFAZ_DOBLE_BUFFER: u32 = 1 << 1;
// FfxApiBackbufferTransferFunction.
pub const TRANSFERENCIA_SRGB: u32 = 0;
pub const TRANSFERENCIA_PQ: u32 = 1;

/// `FFX_UPSCALER_MAKE_VERSION(4, 1, 2)`: la versión de las cabeceras transcritas.
pub const VERSION_API_ESCALADO: u32 = (4 << 22) | (1 << 12) | 2;

// FfxApiCreateContextUpscaleFlags.
pub const CREAR_PROFUNDIDAD_INVERTIDA: u32 = 1 << 3;
pub const CREAR_PROFUNDIDAD_INFINITA: u32 = 1 << 4;
pub const CREAR_AUTO_EXPOSICION: u32 = 1 << 5;
pub const CREAR_COLOR_NO_LINEAL: u32 = 1 << 8;
// FfxApiDispatchFsrUpscaleFlags.
pub const DESPACHO_COLOR_SRGB: u32 = 1 << 1;

// FfxApiSurfaceFormat (posición en el enum de `ffx_api_types.h`).
pub const FORMATO_R8G8B8A8_UNORM: u32 = 10;
pub const FORMATO_B8G8R8A8_UNORM: u32 = 14;
pub const FORMATO_R10G10B10A2_UNORM: u32 = 17;
pub const FORMATO_R16G16_FLOAT: u32 = 18;
pub const FORMATO_R32_FLOAT: u32 = 28;

// FfxApiResourceUsage / FfxApiResourceState / FfxApiResourceType.
pub const USO_SOLO_LECTURA: u32 = 0;
pub const USO_UAV: u32 = 1 << 1;
pub const ESTADO_UAV: u32 = 1 << 1;
pub const ESTADO_LECTURA_COMPUTO: u32 = 1 << 2;
pub const ESTADO_LECTURA_PIXEL_COMPUTO: u32 = (1 << 3) | (1 << 2);
pub const ESTADO_COPIA_ORIGEN: u32 = 1 << 4;
pub const ESTADO_COPIA_DESTINO: u32 = 1 << 5;
pub const ESTADO_PRESENTAR: u32 = 1 << 7;
pub const ESTADO_RENDER: u32 = 1 << 8;
pub const TIPO_TEXTURA_2D: u32 = 2;

/// Bit 31 de un id de versión: la ofrece el driver (no la DLL cargada).
pub const VERSION_DEL_DRIVER: u64 = 1 << 31;

/// Nombre de un código de retorno (para los registros).
pub fn nombre_codigo(c: u32) -> &'static str {
    match c {
        0 => "OK",
        1 => "ERROR",
        2 => "ERROR_UNKNOWN_DESCTYPE",
        3 => "ERROR_RUNTIME_ERROR",
        4 => "NO_PROVIDER",
        5 => "ERROR_MEMORY",
        6 => "ERROR_PARAMETER",
        7 => "PROVIDER_NO_SUPPORT_NEW_DESCTYPE",
        _ => "UNKNOWN",
    }
}

// --- Biblioteca ---------------------------------------------------------------------------------

type FnCrear = unsafe extern "C" fn(*mut *mut c_void, *mut Cabecera, *const c_void) -> u32;
type FnDestruir = unsafe extern "C" fn(*mut *mut c_void, *const c_void) -> u32;
type FnConsultar = unsafe extern "C" fn(*mut *mut c_void, *mut Cabecera) -> u32;
type FnConfigurar = unsafe extern "C" fn(*mut *mut c_void, *const Cabecera) -> u32;
type FnDespachar = unsafe extern "C" fn(*mut *mut c_void, *const Cabecera) -> u32;

/// La DLL de la API de FSR cargada. Vive todo el proceso (no se descarga nunca: el proveedor del
/// driver puede dejar hilos propios).
pub struct Biblioteca {
    pub ruta: PathBuf,
    crear: FnCrear,
    destruir: FnDestruir,
    consultar: FnConsultar,
    configurar: FnConfigurar,
    despachar: FnDespachar,
}

static BIBLIOTECA: Mutex<Option<Result<&'static Biblioteca, String>>> = Mutex::new(None);
static OTRAS: Mutex<Vec<&'static Biblioteca>> = Mutex::new(Vec::new());

/// `System32\amd_fidelityfx_dx12.dll` (la del driver AMD).
pub fn ruta_del_driver() -> PathBuf {
    sistema().join("amd_fidelityfx_dx12.dll")
}

fn sistema() -> PathBuf {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
    let mut buf = [0u16; 512];
    // SAFETY: búfer válido del tamaño indicado.
    let n = unsafe { GetSystemDirectoryW(Some(&mut buf)) } as usize;
    if n > 0 && n < buf.len() {
        return std::ffi::OsString::from_wide(&buf[..n]).into();
    }
    let raiz = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    PathBuf::from(raiz).join("System32")
}

impl Biblioteca {
    /// La del driver AMD (se carga una sola vez por proceso).
    pub fn del_driver() -> Result<&'static Biblioteca, String> {
        let mut g = BIBLIOTECA.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(r) = g.as_ref() {
            return r.clone();
        }
        let r = Biblioteca::cargar(&ruta_del_driver()).map(|b| &*Box::leak(Box::new(b)));
        if let Err(e) = &r {
            tracing::info!("upscale: AMD FSR API unavailable: {e}");
        }
        *g = Some(r.clone());
        r
    }

    /// Otra DLL con la misma API (el «loader» firmado del SDK, `amd_fidelityfx_loader_dx12.dll`,
    /// que busca los efectos en su misma carpeta). Se carga una sola vez por ruta.
    pub fn de_ruta(ruta: &Path) -> Result<&'static Biblioteca, String> {
        let mut g = OTRAS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(b) = g.iter().find(|b| b.ruta == ruta) {
            return Ok(b);
        }
        let b: &'static Biblioteca = Box::leak(Box::new(Biblioteca::cargar(ruta)?));
        g.push(b);
        Ok(b)
    }

    fn cargar(ruta: &Path) -> Result<Biblioteca, String> {
        if !ruta.is_file() {
            return Err(format!("{} not found", ruta.display()));
        }
        use libloading::os::windows::{
            Library, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
        };
        // SAFETY: DLL firmada del driver; sus dependencias se buscan solo en su carpeta y en
        // System32 (no en la carpeta de trabajo).
        let lib = unsafe {
            Library::load_with_flags(
                ruta,
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        }
        .map_err(|e| format!("{}: {e}", ruta.display()))?;
        // SAFETY: firmas de `ffx_api.h`; la DLL no se descarga (se olvida `lib`).
        let b = unsafe {
            let crear = *lib
                .get::<FnCrear>(b"ffxCreateContext\0")
                .map_err(|e| format!("ffxCreateContext: {e}"))?;
            let destruir = *lib
                .get::<FnDestruir>(b"ffxDestroyContext\0")
                .map_err(|e| format!("ffxDestroyContext: {e}"))?;
            let consultar = *lib
                .get::<FnConsultar>(b"ffxQuery\0")
                .map_err(|e| format!("ffxQuery: {e}"))?;
            let configurar = *lib
                .get::<FnConfigurar>(b"ffxConfigure\0")
                .map_err(|e| format!("ffxConfigure: {e}"))?;
            let despachar = *lib
                .get::<FnDespachar>(b"ffxDispatch\0")
                .map_err(|e| format!("ffxDispatch: {e}"))?;
            Biblioteca {
                ruta: ruta.to_owned(),
                crear,
                destruir,
                consultar,
                configurar,
                despachar,
            }
        };
        std::mem::forget(lib);
        Ok(b)
    }

    /// `ffxCreateContext`.
    ///
    /// # Safety
    /// `desc` encabeza una cadena válida de descriptores que viven durante la llamada.
    pub unsafe fn crear(&self, contexto: &mut *mut c_void, desc: *mut Cabecera) -> u32 {
        // SAFETY: lo garantiza quien llama.
        unsafe { (self.crear)(contexto, desc, core::ptr::null()) }
    }

    /// `ffxDestroyContext`.
    ///
    /// # Safety
    /// `contexto` lo creó [`Biblioteca::crear`] y nadie más lo usa.
    pub unsafe fn destruir(&self, contexto: &mut *mut c_void) -> u32 {
        // SAFETY: lo garantiza quien llama.
        unsafe { (self.destruir)(contexto, core::ptr::null()) }
    }

    /// `ffxQuery` (`contexto` nulo para las consultas sin contexto).
    ///
    /// # Safety
    /// Como [`Biblioteca::crear`]; los punteros de salida del descriptor deben ser válidos.
    pub unsafe fn consultar(&self, contexto: *mut *mut c_void, desc: *mut Cabecera) -> u32 {
        // SAFETY: lo garantiza quien llama.
        unsafe { (self.consultar)(contexto, desc) }
    }

    /// `ffxConfigure`.
    ///
    /// # Safety
    /// Como [`Biblioteca::crear`]; `contexto` lo creó esta biblioteca.
    pub unsafe fn configurar(&self, contexto: &mut *mut c_void, desc: *const Cabecera) -> u32 {
        // SAFETY: lo garantiza quien llama.
        unsafe { (self.configurar)(contexto, desc) }
    }

    /// `ffxDispatch`.
    ///
    /// # Safety
    /// Como [`Biblioteca::crear`]; los recursos del descriptor deben estar vivos y en el estado
    /// declarado.
    pub unsafe fn despachar(&self, contexto: &mut *mut c_void, desc: *const Cabecera) -> u32 {
        // SAFETY: lo garantiza quien llama.
        unsafe { (self.despachar)(contexto, desc) }
    }

    /// Versiones de FSR (escalado) que ofrece esta biblioteca (y el driver) para `dispositivo`
    /// (`ID3D12Device*`), en el orden que las da la API.
    ///
    /// # Safety
    /// `dispositivo` es un `ID3D12Device` vivo.
    pub unsafe fn versiones(&self, dispositivo: *mut c_void) -> Vec<Version> {
        // SAFETY: lo garantiza quien llama.
        unsafe { self.versiones_de(TIPO_CREAR_ESCALADO, dispositivo) }
    }

    /// Versiones que ofrece esta biblioteca (y el driver) del efecto cuyo descriptor de creación
    /// es `tipo_creacion` (escalado, generación de cuadros o su swapchain).
    ///
    /// # Safety
    /// `dispositivo` es un `ID3D12Device` vivo (o nulo si el efecto no lo pide).
    pub unsafe fn versiones_de(&self, tipo_creacion: u64, dispositivo: *mut c_void) -> Vec<Version> {
        let mut cantidad = 0u64;
        let mut q = ConsultaVersiones {
            cabecera: Cabecera::de(TIPO_CONSULTA_VERSIONES),
            tipo_creacion,
            dispositivo,
            cantidad: &mut cantidad,
            ids: core::ptr::null_mut(),
            nombres: core::ptr::null_mut(),
        };
        // SAFETY: descriptor válido; solo cuenta.
        let r = unsafe { self.consultar(core::ptr::null_mut(), &mut q.cabecera) };
        if r != OK || cantidad == 0 {
            return Vec::new();
        }
        let n = cantidad.min(64) as usize;
        let mut ids = vec![0u64; n];
        let mut nombres: Vec<*const c_char> = vec![core::ptr::null(); n];
        cantidad = n as u64;
        q.cantidad = &mut cantidad;
        q.ids = ids.as_mut_ptr();
        q.nombres = nombres.as_mut_ptr();
        // SAFETY: arreglos de `n` elementos; los nombres se copian enseguida (la API avisa de
        // que algunos viven en memoria global que otra consulta puede pisar).
        let r = unsafe { self.consultar(core::ptr::null_mut(), &mut q.cabecera) };
        if r != OK {
            return Vec::new();
        }
        ids.iter()
            .zip(&nombres)
            .take(cantidad as usize)
            .map(|(&id, &nombre)| Version {
                id,
                // SAFETY: nombres que acaba de dar la consulta (cadenas de la DLL).
                nombre: unsafe { texto(nombre) },
            })
            .collect()
    }
}

/// Una versión de FSR que se puede pedir.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub id: u64,
    pub nombre: String,
}

impl Version {
    /// La ofrece el driver (nombre con « *» o bit 31 del id).
    pub fn del_driver(&self) -> bool {
        self.id & VERSION_DEL_DRIVER != 0 || self.nombre.trim_end().ends_with('*')
    }

    /// (mayor, menor, parche) leído del nombre («FSR 4.1.2 *» → (4, 1, 2)).
    pub fn numero(&self) -> (u32, u32, u32) {
        numero_de(&self.nombre)
    }
}

/// (mayor, menor, parche) del primer número con puntos de `nombre`.
pub fn numero_de(nombre: &str) -> (u32, u32, u32) {
    let Some(inicio) = nombre.find(|c: char| c.is_ascii_digit()) else {
        return (0, 0, 0);
    };
    let mut partes = nombre[inicio..]
        .split(|c: char| !c.is_ascii_digit() && c != '.')
        .next()
        .unwrap_or("")
        .split('.')
        .map(|p| p.parse::<u32>().unwrap_or(0));
    (
        partes.next().unwrap_or(0),
        partes.next().unwrap_or(0),
        partes.next().unwrap_or(0),
    )
}

/// Copia una cadena de C (o vacía si es nula).
///
/// # Safety
/// `p` es nulo o apunta a una cadena terminada en cero, viva mientras dura la llamada.
pub unsafe fn texto(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: lo garantiza quien llama.
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

/// Recibe los mensajes de la API (en UTF-16) y los pasa al registro.
///
/// # Safety
/// `texto` es nulo o una cadena UTF-16 terminada en cero (la da la API de FidelityFX).
pub unsafe extern "C" fn registrar_mensaje(tipo: u32, texto: *const u16) {
    if texto.is_null() {
        return;
    }
    // SAFETY: cadena UTF-16 terminada en cero que da la API; se lee hasta el cero (con tope).
    let mut n = 0usize;
    unsafe {
        while n < 4096 && *texto.add(n) != 0 {
            n += 1;
        }
    }
    // SAFETY: `n` elementos leídos arriba.
    let s = String::from_utf16_lossy(unsafe { core::slice::from_raw_parts(texto, n) });
    if tipo == 0 {
        tracing::warn!("upscale: FSR: {s}");
    } else {
        tracing::debug!("upscale: FSR: {s}");
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn tamanos_de_las_estructuras_como_en_c() {
        // x64: punteros de 8 bytes, `bool` de 1.
        assert_eq!(core::mem::size_of::<Cabecera>(), 16);
        assert_eq!(core::mem::size_of::<DescripcionRecurso>(), 32);
        assert_eq!(core::mem::size_of::<Recurso>(), 48);
        assert_eq!(core::mem::size_of::<CrearEscalado>(), 48);
        assert_eq!(core::mem::offset_of!(CrearEscalado, mensaje), 40);
        assert_eq!(core::mem::offset_of!(DespachoEscalado, color), 24);
        assert_eq!(core::mem::offset_of!(DespachoEscalado, salida), 24 + 6 * 48);
        assert_eq!(core::mem::offset_of!(DespachoEscalado, jitter), 24 + 7 * 48);
        assert_eq!(core::mem::offset_of!(DespachoEscalado, afilar), 392);
        assert_eq!(core::mem::offset_of!(DespachoEscalado, nitidez), 396);
        assert_eq!(core::mem::offset_of!(DespachoEscalado, reiniciar), 408);
        assert_eq!(core::mem::offset_of!(DespachoEscalado, banderas), 428);
        assert_eq!(core::mem::size_of::<DespachoEscalado>(), 432);
        assert_eq!(core::mem::size_of::<ConsultaVersiones>(), 56);
    }

    #[test]
    fn generacion_como_en_c() {
        use core::mem::{offset_of, size_of};
        assert_eq!(size_of::<CrearGeneracion>(), 40);
        assert_eq!(offset_of!(CrearGeneracion, formato_buffer), 36);
        assert_eq!(size_of::<VersionApi>(), 24);
        assert_eq!(offset_of!(ConfigurarGeneracion, habilitada), 56);
        assert_eq!(offset_of!(ConfigurarGeneracion, asincrona), 57);
        assert_eq!(offset_of!(ConfigurarGeneracion, sin_hud), 64);
        assert_eq!(offset_of!(ConfigurarGeneracion, banderas), 112);
        assert_eq!(offset_of!(ConfigurarGeneracion, solo_generados), 116);
        assert_eq!(offset_of!(ConfigurarGeneracion, rectangulo), 120);
        assert_eq!(offset_of!(ConfigurarGeneracion, id_cuadro), 136);
        assert_eq!(size_of::<ConfigurarGeneracion>(), 144);
        assert_eq!(offset_of!(PrepararGeneracion, lista), 32);
        assert_eq!(offset_of!(PrepararGeneracion, delta_ms), 64);
        assert_eq!(offset_of!(PrepararGeneracion, reiniciar), 68);
        assert_eq!(offset_of!(PrepararGeneracion, cerca), 72);
        assert_eq!(offset_of!(PrepararGeneracion, profundidad), 88);
        assert_eq!(offset_of!(PrepararGeneracion, vectores), 136);
        assert_eq!(offset_of!(PrepararGeneracion, camara_posicion), 184);
        assert_eq!(offset_of!(PrepararGeneracion, camara_adelante), 220);
        assert_eq!(size_of::<PrepararGeneracion>(), 232);
        assert_eq!(offset_of!(DespachoGeneracion, salidas), 72);
        assert_eq!(offset_of!(DespachoGeneracion, cuantos), 264);
        assert_eq!(offset_of!(DespachoGeneracion, reiniciar), 268);
        assert_eq!(offset_of!(DespachoGeneracion, transferencia), 272);
        assert_eq!(offset_of!(DespachoGeneracion, rectangulo), 284);
        assert_eq!(offset_of!(DespachoGeneracion, id_cuadro), 304);
        assert_eq!(size_of::<DespachoGeneracion>(), 312);
        assert_eq!(offset_of!(LlamadaPresentarDesc, buffer_actual), 32);
        assert_eq!(offset_of!(LlamadaPresentarDesc, interfaz), 80);
        assert_eq!(offset_of!(LlamadaPresentarDesc, salida), 128);
        assert_eq!(offset_of!(LlamadaPresentarDesc, generado), 176);
        assert_eq!(offset_of!(LlamadaPresentarDesc, id_cuadro), 184);
        assert_eq!(size_of::<CrearSwapchainHwnd>(), 64);
        assert_eq!(size_of::<RegistrarInterfaz>(), 72);
        assert_eq!(size_of::<ClaveValorSwapchain>(), 40);
    }

    #[test]
    fn numero_de_version() {
        assert_eq!(numero_de("FSR 4.1.2 *"), (4, 1, 2));
        assert_eq!(numero_de("3.1.6"), (3, 1, 6));
        assert_eq!(numero_de("FSR 3.1"), (3, 1, 0));
        assert_eq!(numero_de("sin número"), (0, 0, 0));
        let v = Version {
            id: 0x8000_0000 | 42,
            nombre: "FSR 4.1.2".into(),
        };
        assert!(v.del_driver());
        let v = Version {
            id: 42,
            nombre: "FSR 4.1.2 *".into(),
        };
        assert!(v.del_driver());
        let v = Version {
            id: 42,
            nombre: "3.1.6".into(),
        };
        assert!(!v.del_driver());
    }
}
