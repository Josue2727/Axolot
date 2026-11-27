// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//
// Las constantes, nombres de propiedades y el orden de las tablas virtuales de este archivo se
// transcribieron de las cabeceras públicas de AMD AMF, forma C (no C++) de las vtables:
//   repositorio GPUOpen-LibrariesAndSDKs/AMF, tag v1.5.3
//   (commit 57ee0cfb0e1a08d9041f77435653794c1b012be0),
//   amf/public/include/core/{Factory,Context,Surface,Plane,Data,PropertyStorage,Variant,
//   Interface,Result,Platform,Version}.h y amf/public/include/components/{Component,HQScaler,
//   FRC}.h.
// Esas cabeceras se distribuyen con el siguiente aviso, que se conserva aquí:
//
// MIT license
//
// Copyright (c) 2026 Advanced Micro Devices, Inc. All rights reserved.
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.  IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
// THE SOFTWARE.

//! FFI mínima de AMF: solo lo que usan VideoSR (HQScaler) y FRC sobre D3D11.
//!
//! Las vtables se declaran como `#[repr(C)]` con *todas* las entradas anteriores a la última que
//! usamos (las que no usamos van como [`Hueco`]), y unas aserciones en tiempo de compilación
//! comprueban el índice de cada método contra la cabecera. En Windows x64 `AMF_STD_CALL` y
//! `AMF_CDECL_CALL` son la convención de llamada de C, es decir `extern "system"`/`extern "C"`.

#![allow(dead_code)]

use core::ffi::{c_long, c_void};

/// `AMF_RESULT` (enum de C: `int`).
pub type AmfResult = i32;

/// Entrada de vtable que no usamos; solo ocupa su sitio.
pub type Hueco = *const c_void;

// --- Result.h ------------------------------------------------------------------------------------

pub const AMF_OK: AmfResult = 0;
pub const AMF_FAIL: AmfResult = 1;
pub const AMF_INVALID_ARG: AmfResult = 4;
pub const AMF_NOT_SUPPORTED: AmfResult = 10;
pub const AMF_NOT_FOUND: AmfResult = 11;
pub const AMF_NO_DEVICE: AmfResult = 17;
pub const AMF_DIRECTX_FAILED: AmfResult = 18;
pub const AMF_EOF: AmfResult = 23;
pub const AMF_REPEAT: AmfResult = 24;
pub const AMF_INPUT_FULL: AmfResult = 25;
pub const AMF_NEED_MORE_INPUT: AmfResult = 44;

/// Nombres de `AMF_RESULT` en el orden del enum (el índice es el código).
pub const NOMBRES_RESULTADO: [&str; 46] = [
    "AMF_OK",
    "AMF_FAIL",
    "AMF_UNEXPECTED",
    "AMF_ACCESS_DENIED",
    "AMF_INVALID_ARG",
    "AMF_OUT_OF_RANGE",
    "AMF_OUT_OF_MEMORY",
    "AMF_INVALID_POINTER",
    "AMF_NO_INTERFACE",
    "AMF_NOT_IMPLEMENTED",
    "AMF_NOT_SUPPORTED",
    "AMF_NOT_FOUND",
    "AMF_ALREADY_INITIALIZED",
    "AMF_NOT_INITIALIZED",
    "AMF_INVALID_FORMAT",
    "AMF_WRONG_STATE",
    "AMF_FILE_NOT_OPEN",
    "AMF_NO_DEVICE",
    "AMF_DIRECTX_FAILED",
    "AMF_OPENCL_FAILED",
    "AMF_GLX_FAILED",
    "AMF_XV_FAILED",
    "AMF_ALSA_FAILED",
    "AMF_EOF",
    "AMF_REPEAT",
    "AMF_INPUT_FULL",
    "AMF_RESOLUTION_CHANGED",
    "AMF_RESOLUTION_UPDATED",
    "AMF_INVALID_DATA_TYPE",
    "AMF_INVALID_RESOLUTION",
    "AMF_CODEC_NOT_SUPPORTED",
    "AMF_SURFACE_FORMAT_NOT_SUPPORTED",
    "AMF_SURFACE_MUST_BE_SHARED",
    "AMF_DECODER_NOT_PRESENT",
    "AMF_DECODER_SURFACE_ALLOCATION_FAILED",
    "AMF_DECODER_NO_FREE_SURFACES",
    "AMF_ENCODER_NOT_PRESENT",
    "AMF_DEM_ERROR",
    "AMF_DEM_PROPERTY_READONLY",
    "AMF_DEM_REMOTE_DISPLAY_CREATE_FAILED",
    "AMF_DEM_START_ENCODING_FAILED",
    "AMF_DEM_QUERY_OUTPUT_FAILED",
    "AMF_TAN_CLIPPING_WAS_REQUIRED",
    "AMF_TAN_UNSUPPORTED_VERSION",
    "AMF_NEED_MORE_INPUT",
    "AMF_VULKAN_FAILED",
];

// --- Version.h / Factory.h -----------------------------------------------------------------------

/// `AMF_MAKE_FULL_VERSION(major, minor, release, build)`.
pub const fn version_completa(major: u16, minor: u16, release: u16, build: u16) -> u64 {
    ((major as u64) << 48) | ((minor as u64) << 32) | ((release as u64) << 16) | build as u64
}

/// Versión de las cabeceras transcritas (`AMF_FULL_VERSION` de v1.5.3).
pub const AMF_FULL_VERSION: u64 = version_completa(1, 5, 3, 0);

/// Separa una versión completa en (major, minor, release, build).
pub const fn partes_version(v: u64) -> (u16, u16, u16, u16) {
    (
        (v >> 48) as u16,
        (v >> 32) as u16,
        (v >> 16) as u16,
        v as u16,
    )
}

pub const AMF_INIT_FUNCTION_NAME: &[u8] = b"AMFInit\0";
pub const AMF_QUERY_VERSION_FUNCTION_NAME: &[u8] = b"AMFQueryVersion\0";

/// `AMFInit_Fn` (`AMF_CDECL_CALL`).
pub type AmfInitFn = unsafe extern "C" fn(version: u64, fabrica: *mut *mut c_void) -> AmfResult;
/// `AMFQueryVersion_Fn` (`AMF_CDECL_CALL`).
pub type AmfQueryVersionFn = unsafe extern "C" fn(version: *mut u64) -> AmfResult;

// --- Data.h / Surface.h / Plane.h ----------------------------------------------------------------

pub const AMF_MEMORY_DX11: i64 = 3;
pub const AMF_DX11_0: i32 = 110;
pub const AMF_DX11_1: i32 = 111;

pub const AMF_SURFACE_NV12: i32 = 1;
pub const AMF_SURFACE_BGRA: i32 = 3;
pub const AMF_SURFACE_RGBA: i32 = 5;

// --- Variant.h -----------------------------------------------------------------------------------

pub const AMF_VARIANT_EMPTY: i32 = 0;
pub const AMF_VARIANT_BOOL: i32 = 1;
pub const AMF_VARIANT_INT64: i32 = 2;
pub const AMF_VARIANT_DOUBLE: i32 = 3;
pub const AMF_VARIANT_SIZE: i32 = 5;
pub const AMF_VARIANT_FLOAT: i32 = 13;

/// `AMFVariantStruct`: el tipo (`AMF_VARIANT_TYPE`, 4 bytes) y una unión de 16 bytes alineada a 8
/// (la mayor es `AMFRect`/`AMFFloatVector4D`). 24 bytes en total.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Variante {
    pub tipo: i32,
    pub valor: [u64; 2],
}

impl Variante {
    pub const VACIA: Variante = Variante {
        tipo: AMF_VARIANT_EMPTY,
        valor: [0, 0],
    };

    /// `amf_bool` (1 byte en el primer byte de la unión).
    pub const fn booleano(v: bool) -> Self {
        Self {
            tipo: AMF_VARIANT_BOOL,
            valor: [v as u64, 0],
        }
    }

    pub const fn entero(v: i64) -> Self {
        Self {
            tipo: AMF_VARIANT_INT64,
            valor: [v as u64, 0],
        }
    }

    /// `amf_float` (4 bytes al inicio de la unión; el resto en cero).
    pub fn flotante(v: f32) -> Self {
        Self {
            tipo: AMF_VARIANT_FLOAT,
            valor: [v.to_bits() as u64, 0],
        }
    }

    /// `amf_double` (8 bytes al inicio de la unión).
    pub fn doble(v: f64) -> Self {
        Self {
            tipo: AMF_VARIANT_DOUBLE,
            valor: [v.to_bits(), 0],
        }
    }

    /// `AMFSize { amf_int32 width; amf_int32 height; }` en little-endian.
    pub const fn tamano(ancho: i32, alto: i32) -> Self {
        Self {
            tipo: AMF_VARIANT_SIZE,
            valor: [(ancho as u32 as u64) | ((alto as u32 as u64) << 32), 0],
        }
    }

    /// Lee un `int64Value` si la variante es de ese tipo.
    pub const fn como_entero(&self) -> Option<i64> {
        if self.tipo == AMF_VARIANT_INT64 {
            Some(self.valor[0] as i64)
        } else {
            None
        }
    }
}

// --- Nombres de componentes y propiedades (wchar_t = UTF-16 en Windows) --------------------------

/// Convierte un literal ASCII en UTF-16 terminado en cero, en tiempo de compilación.
pub const fn ancho<const N: usize>(s: &str) -> [u16; N] {
    let b = s.as_bytes();
    assert!(b.len() + 1 == N);
    let mut out = [0u16; N];
    let mut i = 0;
    while i < b.len() {
        assert!(b[i] < 0x80);
        out[i] = b[i] as u16;
        i += 1;
    }
    out
}

/// Nombre de componente o propiedad: el `L"..."` que espera AMF y el texto para los errores.
#[derive(Clone, Copy, Debug)]
pub struct Nombre {
    pub texto: &'static str,
    /// UTF-16 terminado en cero.
    pub ancho: &'static [u16],
}

/// `L"..."` como [`Nombre`].
macro_rules! w {
    ($s:literal) => {{
        const S: &str = $s;
        const A: [u16; S.len() + 1] = ancho::<{ S.len() + 1 }>(S);
        Nombre {
            texto: S,
            ancho: &A,
        }
    }};
}

// HQScaler.h
pub const AMF_HQ_SCALER: Nombre = w!("AMFHQScaler");
pub const AMF_HQ_SCALER_ALGORITHM: Nombre = w!("HQScalerAlgorithm");
pub const AMF_HQ_SCALER_ENGINE_TYPE: Nombre = w!("HQScalerEngineType");
pub const AMF_HQ_SCALER_OUTPUT_SIZE: Nombre = w!("HQSOutputSize");
pub const AMF_HQ_SCALER_KEEP_ASPECT_RATIO: Nombre = w!("KeepAspectRatio");
pub const AMF_HQ_SCALER_FILL: Nombre = w!("Fill");
pub const AMF_HQ_SCALER_FROM_SRGB: Nombre = w!("FromSRGB");
pub const AMF_HQ_SCALER_SHARPNESS: Nombre = w!("HQScalerSharpness");

pub const AMF_HQ_SCALER_ALGORITHM_BILINEAR: i64 = 0;
pub const AMF_HQ_SCALER_ALGORITHM_BICUBIC: i64 = 1;
pub const AMF_HQ_SCALER_ALGORITHM_VIDEOSR1_0: i64 = 2;
pub const AMF_HQ_SCALER_ALGORITHM_POINT: i64 = 3;
pub const AMF_HQ_SCALER_ALGORITHM_VIDEOSR1_1: i64 = 4;

// FRC.h
pub const AMF_FRC: Nombre = w!("AMFFRC");
pub const AMF_FRC_ENGINE_TYPE: Nombre = w!("FRCEngineType");
pub const AMF_FRC_OUTPUT_SIZE: Nombre = w!("FRCSOutputSize");
pub const AMF_FRC_MODE: Nombre = w!("FRCMode");
pub const AMF_FRC_ENABLE_FALLBACK: Nombre = w!("FRCEnableFallback");
pub const AMF_FRC_INDICATOR: Nombre = w!("FRCIndicator");
pub const AMF_FRC_PROFILE: Nombre = w!("FRCProfile");
pub const AMF_FRC_MV_SEARCH_MODE: Nombre = w!("FRCMVSEARCHMODE");
pub const AMF_FRC_USE_FUTURE_FRAME: Nombre = w!("FRCUseFutureFrame");

pub const FRC_ENGINE_DX11: i64 = 3;
pub const FRC_ONLY_INTERPOLATED: i64 = 2;
pub const FRC_PROFILE_LOW: i64 = 0;
pub const FRC_PROFILE_HIGH: i64 = 1;
pub const FRC_PROFILE_SUPER: i64 = 2;
pub const FRC_MV_SEARCH_NATIVE: i64 = 0;
pub const FRC_MV_SEARCH_PERFORMANCE: i64 = 1;

// --- Interface.h ---------------------------------------------------------------------------------

/// `AMFGuid` (misma disposición que un GUID de Windows).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Guid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

/// `AMFSurface` IID: 0x3075dbe3, 0x8718, 0x4cfa, 0x86, 0xfb, 0x21, 0x14, 0xc0, 0xa5, 0xa4, 0x51.
pub const IID_AMF_SURFACE: Guid = Guid {
    data1: 0x3075dbe3,
    data2: 0x8718,
    data3: 0x4cfa,
    data4: [0x86, 0xfb, 0x21, 0x14, 0xc0, 0xa5, 0xa4, 0x51],
};

/// `AMFInterfaceVtbl`: Acquire, Release, QueryInterface (índices 0..=2).
#[repr(C)]
pub struct InterfazVtbl {
    pub acquire: unsafe extern "system" fn(this: *mut c_void) -> c_long,
    pub release: unsafe extern "system" fn(this: *mut c_void) -> c_long,
    pub query_interface: unsafe extern "system" fn(
        this: *mut c_void,
        iid: *const Guid,
        salida: *mut *mut c_void,
    ) -> AmfResult,
}

/// Bloque `AMFPropertyStorage` (índices 3..=12 en toda interfaz que lo hereda).
#[repr(C)]
pub struct PropiedadesVtbl {
    pub set_property: unsafe extern "system" fn(
        this: *mut c_void,
        nombre: *const u16,
        valor: Variante,
    ) -> AmfResult,
    pub get_property: unsafe extern "system" fn(
        this: *mut c_void,
        nombre: *const u16,
        valor: *mut Variante,
    ) -> AmfResult,
    /// HasProperty, GetPropertyCount, GetPropertyAt, Clear, AddTo, CopyTo, AddObserver,
    /// RemoveObserver.
    pub _resto: [Hueco; 8],
}

/// Prefijo común de `AMFContextVtbl`, `AMFComponentVtbl`, `AMFSurfaceVtbl`...: interfaz +
/// almacén de propiedades.
#[repr(C)]
pub struct ConPropiedadesVtbl {
    pub interfaz: InterfazVtbl,
    pub propiedades: PropiedadesVtbl,
}

// --- Factory.h -----------------------------------------------------------------------------------

/// `AMFFactoryVtbl` (la fábrica no hereda de `AMFInterface`: empieza en CreateContext).
#[repr(C)]
pub struct FabricaVtbl {
    pub create_context:
        unsafe extern "system" fn(this: *mut c_void, contexto: *mut *mut c_void) -> AmfResult,
    pub create_component: unsafe extern "system" fn(
        this: *mut c_void,
        contexto: *mut c_void,
        id: *const u16,
        componente: *mut *mut c_void,
    ) -> AmfResult,
}

// --- Context.h -----------------------------------------------------------------------------------

/// `AMFContextVtbl` hasta `CreateSurfaceFromDX11Native` (índice 49).
#[repr(C)]
pub struct ContextoVtbl {
    pub base: ConPropiedadesVtbl,
    /// 13
    pub terminate: unsafe extern "system" fn(this: *mut c_void) -> AmfResult,
    /// 14..=17: InitDX9, GetDX9Device, LockDX9, UnlockDX9.
    pub _dx9: [Hueco; 4],
    /// 18
    pub init_dx11: unsafe extern "system" fn(
        this: *mut c_void,
        dispositivo: *mut c_void,
        version: i32,
    ) -> AmfResult,
    /// 19..=21: GetDX11Device, LockDX11, UnlockDX11.
    pub _dx11: [Hueco; 3],
    /// 22..=29: InitOpenCL, GetOpenCLContext, GetOpenCLCommandQueue, GetOpenCLDeviceID,
    /// GetOpenCLComputeFactory, InitOpenCLEx, LockOpenCL, UnlockOpenCL.
    pub _opencl: [Hueco; 8],
    /// 30..=34: InitOpenGL, GetOpenGLContext, GetOpenGLDrawable, LockOpenGL, UnlockOpenGL.
    pub _opengl: [Hueco; 5],
    /// 35..=38: InitXV, GetXVDevice, LockXV, UnlockXV.
    pub _xv: [Hueco; 4],
    /// 39..=42: InitGralloc, GetGrallocDevice, LockGralloc, UnlockGralloc.
    pub _gralloc: [Hueco; 4],
    /// 43..=48: AllocBuffer, AllocSurface, AllocAudioBuffer, CreateBufferFromHostNative,
    /// CreateSurfaceFromHostNative, CreateSurfaceFromDX9Native.
    pub _alloc: [Hueco; 6],
    /// 49
    pub create_surface_from_dx11_native: unsafe extern "system" fn(
        this: *mut c_void,
        textura: *mut c_void,
        superficie: *mut *mut c_void,
        observador: *mut c_void,
    ) -> AmfResult,
}

// --- Data.h / Surface.h --------------------------------------------------------------------------

/// Bloque `AMFData` (índices 13..=22).
#[repr(C)]
pub struct DatosVtbl {
    /// 13..=18: GetMemoryType, Duplicate, Convert, Interop, GetDataType, IsReusable.
    pub _tipo: [Hueco; 6],
    /// 19
    pub set_pts: unsafe extern "system" fn(this: *mut c_void, pts: i64),
    /// 20
    pub get_pts: unsafe extern "system" fn(this: *mut c_void) -> i64,
    /// 21
    pub set_duration: unsafe extern "system" fn(this: *mut c_void, duracion: i64),
    /// 22
    pub get_duration: unsafe extern "system" fn(this: *mut c_void) -> i64,
}

/// `AMFDataVtbl`.
#[repr(C)]
pub struct DatoVtbl {
    pub base: ConPropiedadesVtbl,
    pub datos: DatosVtbl,
}

/// `AMFSurfaceVtbl` hasta `GetPlaneAt` (índice 25).
#[repr(C)]
pub struct SuperficieVtbl {
    pub base: ConPropiedadesVtbl,
    pub datos: DatosVtbl,
    /// 23
    pub get_format: unsafe extern "system" fn(this: *mut c_void) -> i32,
    /// 24
    pub get_planes_count: unsafe extern "system" fn(this: *mut c_void) -> usize,
    /// 25 (el plano no se cuenta: vive mientras viva la superficie).
    pub get_plane_at: unsafe extern "system" fn(this: *mut c_void, indice: usize) -> *mut c_void,
}

/// `AMFPlaneVtbl` hasta `GetHeight` (índice 9).
#[repr(C)]
pub struct PlanoVtbl {
    pub interfaz: InterfazVtbl,
    /// 3
    pub get_type: unsafe extern "system" fn(this: *mut c_void) -> i32,
    /// 4: en DX11 devuelve el `ID3D11Texture2D*` sin AddRef.
    pub get_native: unsafe extern "system" fn(this: *mut c_void) -> *mut c_void,
    /// 5..=7: GetPixelSizeInBytes, GetOffsetX, GetOffsetY.
    pub _medidas: [Hueco; 3],
    /// 8
    pub get_width: unsafe extern "system" fn(this: *mut c_void) -> i32,
    /// 9
    pub get_height: unsafe extern "system" fn(this: *mut c_void) -> i32,
}

// --- Component.h ---------------------------------------------------------------------------------

/// `AMFComponentVtbl` hasta `QueryOutput` (índice 23).
#[repr(C)]
pub struct ComponenteVtbl {
    pub base: ConPropiedadesVtbl,
    /// 13..=16: GetPropertiesInfoCount, GetPropertyInfoAt/GetPropertyInfo (orden invertido por
    /// MSVC en Windows, ver Component.h), ValidateProperty.
    pub _propiedades_ex: [Hueco; 4],
    /// 17
    pub init: unsafe extern "system" fn(
        this: *mut c_void,
        formato: i32,
        ancho: i32,
        alto: i32,
    ) -> AmfResult,
    /// 18
    pub reinit: unsafe extern "system" fn(this: *mut c_void, ancho: i32, alto: i32) -> AmfResult,
    /// 19
    pub terminate: unsafe extern "system" fn(this: *mut c_void) -> AmfResult,
    /// 20
    pub drain: unsafe extern "system" fn(this: *mut c_void) -> AmfResult,
    /// 21
    pub flush: unsafe extern "system" fn(this: *mut c_void) -> AmfResult,
    /// 22
    pub submit_input: unsafe extern "system" fn(this: *mut c_void, dato: *mut c_void) -> AmfResult,
    /// 23
    pub query_output:
        unsafe extern "system" fn(this: *mut c_void, dato: *mut *mut c_void) -> AmfResult,
}

// --- Comprobación de índices contra las cabeceras ------------------------------------------------

const _: () = {
    use core::mem::{offset_of, size_of};
    const P: usize = size_of::<usize>();
    assert!(size_of::<Variante>() == 24);
    assert!(offset_of!(Variante, valor) == 8);
    assert!(size_of::<Guid>() == 16);

    assert!(offset_of!(InterfazVtbl, release) == P);
    assert!(offset_of!(InterfazVtbl, query_interface) == 2 * P);
    assert!(offset_of!(ConPropiedadesVtbl, propiedades) == 3 * P);
    assert!(size_of::<ConPropiedadesVtbl>() == 13 * P);

    assert!(offset_of!(FabricaVtbl, create_component) == P);

    assert!(offset_of!(ContextoVtbl, terminate) == 13 * P);
    assert!(offset_of!(ContextoVtbl, init_dx11) == 18 * P);
    assert!(offset_of!(ContextoVtbl, create_surface_from_dx11_native) == 49 * P);

    assert!(offset_of!(DatoVtbl, datos) == 13 * P);
    assert!(offset_of!(SuperficieVtbl, datos) + offset_of!(DatosVtbl, set_pts) == 19 * P);
    assert!(offset_of!(SuperficieVtbl, datos) + offset_of!(DatosVtbl, set_duration) == 21 * P);
    assert!(offset_of!(SuperficieVtbl, get_format) == 23 * P);
    assert!(offset_of!(SuperficieVtbl, get_plane_at) == 25 * P);

    assert!(offset_of!(PlanoVtbl, get_native) == 4 * P);
    assert!(offset_of!(PlanoVtbl, get_width) == 8 * P);
    assert!(offset_of!(PlanoVtbl, get_height) == 9 * P);

    assert!(offset_of!(ComponenteVtbl, init) == 17 * P);
    assert!(offset_of!(ComponenteVtbl, terminate) == 19 * P);
    assert!(offset_of!(ComponenteVtbl, flush) == 21 * P);
    assert!(offset_of!(ComponenteVtbl, submit_input) == 22 * P);
    assert!(offset_of!(ComponenteVtbl, query_output) == 23 * P);
};

/// Lee la vtable de un objeto AMF/COM (el primer campo del objeto es el puntero a la tabla).
///
/// # Safety
/// `obj` debe ser un puntero válido a un objeto cuya vtable empieza con la disposición `V`.
pub unsafe fn vtbl<'a, V>(obj: *mut c_void) -> &'a V {
    // SAFETY: lo garantiza quien llama (ver arriba).
    unsafe { &**(obj as *const *const V) }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Bytes tal como los ve el runtime (los 4 de relleno tras `tipo` quedan en cero).
    fn bytes(v: &Variante) -> [u8; 24] {
        let mut out = [0u8; 24];
        out[0..4].copy_from_slice(&v.tipo.to_le_bytes());
        out[8..16].copy_from_slice(&v.valor[0].to_le_bytes());
        out[16..24].copy_from_slice(&v.valor[1].to_le_bytes());
        out
    }

    #[test]
    fn variante_tamano_empaqueta_ancho_y_alto() {
        let v = Variante::tamano(1920, 1080);
        let b = bytes(&v);
        assert_eq!(
            i32::from_le_bytes(b[0..4].try_into().unwrap()),
            AMF_VARIANT_SIZE
        );
        assert_eq!(i32::from_le_bytes(b[8..12].try_into().unwrap()), 1920);
        assert_eq!(i32::from_le_bytes(b[12..16].try_into().unwrap()), 1080);
        assert_eq!(&b[16..24], &[0u8; 8]);
    }

    #[test]
    fn variante_entero_booleano_y_flotante() {
        let e = Variante::entero(-2);
        assert_eq!(e.tipo, AMF_VARIANT_INT64);
        assert_eq!(e.como_entero(), Some(-2));

        let t = Variante::booleano(true);
        assert_eq!(t.tipo, AMF_VARIANT_BOOL);
        assert_eq!(bytes(&t)[8], 1);
        assert_eq!(Variante::booleano(false).valor, [0, 0]);

        let f = Variante::flotante(0.75);
        assert_eq!(f.tipo, AMF_VARIANT_FLOAT);
        let b = bytes(&f);
        assert_eq!(f32::from_le_bytes(b[8..12].try_into().unwrap()), 0.75);
        assert_eq!(&b[12..16], &[0u8; 4]);
        assert_eq!(f.como_entero(), None);
    }

    #[test]
    fn nombres_anchos_terminan_en_cero() {
        let esperado: Vec<u16> = "HQSOutputSize\0".encode_utf16().collect();
        assert_eq!(AMF_HQ_SCALER_OUTPUT_SIZE.ancho, esperado.as_slice());
        assert_eq!(AMF_HQ_SCALER_OUTPUT_SIZE.texto, "HQSOutputSize");
        assert_eq!(AMF_FRC.ancho.last(), Some(&0));
        assert_eq!(AMF_FRC.ancho.len(), "AMFFRC".len() + 1);
    }

    #[test]
    fn versiones() {
        let v = version_completa(1, 5, 3, 0);
        assert_eq!(v, 0x0001_0005_0003_0000);
        assert_eq!(partes_version(v), (1, 5, 3, 0));
        assert_eq!(AMF_FULL_VERSION, v);
    }

    #[test]
    fn tabla_de_resultados_alineada_con_el_enum() {
        assert_eq!(NOMBRES_RESULTADO[AMF_OK as usize], "AMF_OK");
        assert_eq!(NOMBRES_RESULTADO[AMF_EOF as usize], "AMF_EOF");
        assert_eq!(NOMBRES_RESULTADO[AMF_REPEAT as usize], "AMF_REPEAT");
        assert_eq!(NOMBRES_RESULTADO[AMF_INPUT_FULL as usize], "AMF_INPUT_FULL");
        assert_eq!(
            NOMBRES_RESULTADO[AMF_NEED_MORE_INPUT as usize],
            "AMF_NEED_MORE_INPUT"
        );
        assert_eq!(
            NOMBRES_RESULTADO[AMF_DIRECTX_FAILED as usize],
            "AMF_DIRECTX_FAILED"
        );
    }
}
