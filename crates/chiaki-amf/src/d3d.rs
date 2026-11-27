// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Lo mínimo de COM/D3D11/DXGI que necesitamos sin depender del crate `windows` (el workspace
//! mezcla 0.58 y 0.62): AddRef/Release, QueryInterface, el fabricante del adaptador y la
//! descripción de una textura. Las vtables siguen d3d11.h / dxgi.h del Windows SDK.

use core::ffi::c_void;
use core::ptr;

use crate::sys::{Guid, Hueco};

/// `IUnknown`.
#[repr(C)]
struct DesconocidoVtbl {
    query_interface: unsafe extern "system" fn(
        this: *mut c_void,
        iid: *const Guid,
        salida: *mut *mut c_void,
    ) -> i32,
    add_ref: unsafe extern "system" fn(this: *mut c_void) -> u32,
    release: unsafe extern "system" fn(this: *mut c_void) -> u32,
}

/// `IDXGIDevice`: IUnknown, IDXGIObject (SetPrivateData, SetPrivateDataInterface,
/// GetPrivateData, GetParent) y `GetAdapter` en el índice 7.
#[repr(C)]
struct DispositivoDxgiVtbl {
    base: DesconocidoVtbl,
    _objeto: [Hueco; 4],
    get_adapter: unsafe extern "system" fn(this: *mut c_void, adaptador: *mut *mut c_void) -> i32,
}

/// `IDXGIAdapter`: IUnknown, IDXGIObject, EnumOutputs y `GetDesc` en el índice 8.
#[repr(C)]
struct AdaptadorVtbl {
    base: DesconocidoVtbl,
    _objeto: [Hueco; 4],
    _enum_outputs: Hueco,
    get_desc: unsafe extern "system" fn(this: *mut c_void, desc: *mut DescAdaptador) -> i32,
}

/// `DXGI_ADAPTER_DESC`.
#[repr(C)]
struct DescAdaptador {
    descripcion: [u16; 128],
    fabricante: u32,
    dispositivo: u32,
    subsistema: u32,
    revision: u32,
    memoria_video: usize,
    memoria_sistema: usize,
    memoria_compartida: usize,
    luid_bajo: u32,
    luid_alto: i32,
}

/// `ID3D11Texture2D`: IUnknown, ID3D11DeviceChild (GetDevice en 3, GetPrivateData,
/// SetPrivateData, SetPrivateDataInterface), ID3D11Resource (GetType, SetEvictionPriority,
/// GetEvictionPriority) y `GetDesc` en el índice 10.
#[repr(C)]
struct Textura2dVtbl {
    base: DesconocidoVtbl,
    get_device: unsafe extern "system" fn(this: *mut c_void, dispositivo: *mut *mut c_void),
    _hijo: [Hueco; 3],
    _recurso: [Hueco; 3],
    get_desc: unsafe extern "system" fn(this: *mut c_void, desc: *mut DescTextura),
}

const _: () = {
    use core::mem::{offset_of, size_of};
    const P: usize = size_of::<usize>();
    assert!(offset_of!(DispositivoDxgiVtbl, get_adapter) == 7 * P);
    assert!(offset_of!(AdaptadorVtbl, get_desc) == 8 * P);
    assert!(offset_of!(Textura2dVtbl, get_device) == 3 * P);
    assert!(offset_of!(Textura2dVtbl, get_desc) == 10 * P);
    assert!(size_of::<DescTextura>() == 44);
};

/// `D3D11_TEXTURE2D_DESC`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DescTextura {
    pub ancho: u32,
    pub alto: u32,
    pub mips: u32,
    pub capas: u32,
    /// `DXGI_FORMAT`.
    pub formato: u32,
    pub muestras: u32,
    pub calidad_muestras: u32,
    pub uso: u32,
    pub enlaces: u32,
    pub acceso_cpu: u32,
    pub otros: u32,
}

/// `IID_ID3D11Device` {db6f6ddb-ac77-4e88-8253-819df9bbf140}.
const IID_D3D11_DEVICE: Guid = Guid {
    data1: 0xdb6f6ddb,
    data2: 0xac77,
    data3: 0x4e88,
    data4: [0x82, 0x53, 0x81, 0x9d, 0xf9, 0xbb, 0xf1, 0x40],
};

/// `IID_IDXGIDevice` {54ec77fa-1377-44e6-8c32-88fd5f44c84c}.
const IID_DXGI_DEVICE: Guid = Guid {
    data1: 0x54ec77fa,
    data2: 0x1377,
    data3: 0x44e6,
    data4: [0x8c, 0x32, 0x88, 0xfd, 0x5f, 0x44, 0xc8, 0x4c],
};

/// `IID_ID3D11Texture2D` {6f15aaf2-d208-4e89-9ab4-489535d34f9c}.
const IID_D3D11_TEXTURE2D: Guid = Guid {
    data1: 0x6f15aaf2,
    data2: 0xd208,
    data3: 0x4e89,
    data4: [0x9a, 0xb4, 0x48, 0x95, 0x35, 0xd3, 0x4f, 0x9c],
};

/// Puntero COM propio (Release al soltarlo).
pub(crate) struct Com(*mut c_void);

// SAFETY: los objetos D3D11/DXGI que guardamos (dispositivo y texturas) son de hilo libre en
// cuanto a conteo de referencias; el uso del contexto inmediato lo sincroniza quien llama.
unsafe impl Send for Com {}
unsafe impl Sync for Com {}

impl Com {
    /// Toma una referencia nueva sobre `p` (AddRef).
    ///
    /// # Safety
    /// `p` debe ser un objeto COM válido.
    pub(crate) unsafe fn con_add_ref(p: *mut c_void) -> Self {
        // SAFETY: lo garantiza quien llama.
        unsafe { (vt::<DesconocidoVtbl>(p).add_ref)(p) };
        Com(p)
    }

    pub(crate) fn raw(&self) -> *mut c_void {
        self.0
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: tenemos una referencia propia sobre un objeto COM válido.
        unsafe { (vt::<DesconocidoVtbl>(self.0).release)(self.0) };
    }
}

/// # Safety
/// `p` debe apuntar a un objeto COM cuya vtable empieza como `V`.
unsafe fn vt<'a, V>(p: *mut c_void) -> &'a V {
    // SAFETY: lo garantiza quien llama.
    unsafe { &**(p as *const *const V) }
}

/// QueryInterface que devuelve el puntero propio o `None`.
///
/// # Safety
/// `p` debe ser un objeto COM válido.
unsafe fn consultar(p: *mut c_void, iid: &Guid) -> Option<Com> {
    let mut salida = ptr::null_mut();
    // SAFETY: lo garantiza quien llama; `salida` es un puntero de salida válido.
    let hr = unsafe { (vt::<DesconocidoVtbl>(p).query_interface)(p, iid, &mut salida) };
    (hr >= 0 && !salida.is_null()).then_some(Com(salida))
}

/// Obtiene la interfaz `ID3D11Device` canónica de `dispositivo` (que puede venir como
/// `ID3D11Device1`, `ID3D11Device5`...).
///
/// # Safety
/// `dispositivo` debe ser nulo o un objeto COM válido.
pub(crate) unsafe fn dispositivo_d3d11(dispositivo: *mut c_void) -> Option<Com> {
    if dispositivo.is_null() {
        return None;
    }
    // SAFETY: no nulo y objeto COM por contrato.
    unsafe { consultar(dispositivo, &IID_D3D11_DEVICE) }
}

/// Id PCI del fabricante del adaptador del dispositivo (0x1002 = AMD).
///
/// # Safety
/// `dispositivo` debe ser un `ID3D11Device` válido.
pub(crate) unsafe fn fabricante(dispositivo: *mut c_void) -> Option<u32> {
    // SAFETY: todos los punteros vienen de QueryInterface/GetAdapter correctos.
    unsafe {
        let dxgi = consultar(dispositivo, &IID_DXGI_DEVICE)?;
        let mut adaptador = ptr::null_mut();
        let hr = (vt::<DispositivoDxgiVtbl>(dxgi.raw()).get_adapter)(dxgi.raw(), &mut adaptador);
        if hr < 0 || adaptador.is_null() {
            return None;
        }
        let adaptador = Com(adaptador);
        let mut desc: DescAdaptador = core::mem::zeroed();
        let hr = (vt::<AdaptadorVtbl>(adaptador.raw()).get_desc)(adaptador.raw(), &mut desc);
        (hr >= 0).then_some(desc.fabricante)
    }
}

/// Datos de una textura recibida: su `ID3D11Texture2D` (propio), la descripción y el dispositivo
/// que la creó.
pub(crate) struct InfoTextura {
    pub textura: Com,
    pub desc: DescTextura,
    pub dispositivo: *mut c_void,
}

/// Comprueba que `p` es un `ID3D11Texture2D` y lee su descripción y su dispositivo.
///
/// # Safety
/// `p` debe ser nulo o un objeto COM válido.
pub(crate) unsafe fn info_textura(p: *mut c_void) -> Option<InfoTextura> {
    if p.is_null() {
        return None;
    }
    // SAFETY: `p` es COM por contrato; `textura` es un ID3D11Texture2D tras el QI.
    unsafe {
        let textura = consultar(p, &IID_D3D11_TEXTURE2D)?;
        let tabla = vt::<Textura2dVtbl>(textura.raw());
        let mut desc = DescTextura::default();
        (tabla.get_desc)(textura.raw(), &mut desc);
        let mut dispositivo = ptr::null_mut();
        (tabla.get_device)(textura.raw(), &mut dispositivo);
        if !dispositivo.is_null() {
            // GetDevice hace AddRef; solo queremos comparar el puntero.
            drop(Com(dispositivo));
        }
        Some(InfoTextura {
            textura,
            desc,
            dispositivo,
        })
    }
}
