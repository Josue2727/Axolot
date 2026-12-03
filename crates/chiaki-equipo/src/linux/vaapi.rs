// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! What the GPU decodes, asked to VA-API (the same interface the stream decoder uses first on
//! Linux): for H.264 High, HEVC Main and HEVC Main10, whether there is a decoding entry point
//! and up to which picture size.
//!
//! libva is loaded at run time (`libva.so.2` and `libva-drm.so.2`, which FFmpeg's VA-API code
//! needs anyway); without it, without a render node the user can open, or with a driver that
//! does not start (NVIDIA without nvidia-vaapi-driver), the answer is "not known" and the rules
//! stay with what the processor can take.

use std::ffi::{c_int, c_uint, c_void};
use std::fs::File;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};

use libloading::Library;

use crate::Decodifica;

type VaDisplay = *mut c_void;
type VaStatus = c_int;

const VA_STATUS_SUCCESS: VaStatus = 0;
// `VAProfile` and `VAEntrypoint` in <va/va.h>; the numbers are part of the libva 2 ABI.
const VA_PROFILE_H264_HIGH: c_int = 7;
const VA_PROFILE_HEVC_MAIN: c_int = 17;
const VA_PROFILE_HEVC_MAIN10: c_int = 18;
const VA_ENTRYPOINT_VLD: c_int = 1;
// `VASurfaceAttribType`.
const VA_SURFACE_ATTRIB_MAX_WIDTH: c_uint = 3;
const VA_SURFACE_ATTRIB_MAX_HEIGHT: c_uint = 5;

/// `VASurfaceAttrib`: a type, flags and a `VAGenericValue` (its own type and an 8-byte union).
#[repr(C)]
#[derive(Clone, Copy)]
struct VaSurfaceAttrib {
    tipo: c_uint,
    flags: c_uint,
    tipo_valor: c_uint,
    valor: VaValor,
}

#[repr(C)]
#[derive(Clone, Copy)]
union VaValor {
    entero: i32,
    puntero: *mut c_void,
}

/// The picture heights the rules know (2160, 1080, 720): the tallest one that fits in the
/// largest surface the decoder takes, as a 16:9 picture.
pub fn lineas(max_ancho: u32, max_alto: u32) -> Option<u32> {
    [(3840, 2160), (1920, 1080), (1280, 720)]
        .into_iter()
        .find(|&(ancho, alto)| max_ancho >= ancho && max_alto >= alto)
        .map(|(_, alto)| alto)
}

/// The render node of a graphics card (`/dev/dri/renderD128` for `card1`, for example).
fn nodo_de_render(tarjeta: u32) -> Option<PathBuf> {
    let drm = Path::new("/sys/class/drm")
        .join(format!("card{tarjeta}"))
        .join("device/drm");
    std::fs::read_dir(drm).ok()?.flatten().find_map(|e| {
        let nombre = e.file_name();
        let nombre = nombre.to_string_lossy();
        nombre
            .starts_with("renderD")
            .then(|| Path::new("/dev/dri").join(&*nombre))
    })
}

/// What card number `tarjeta` decodes through VA-API. `None`: it could not be asked.
pub fn decodifica(tarjeta: u32) -> Option<Decodifica> {
    let nodo = nodo_de_render(tarjeta)?;
    let archivo = File::options().read(true).write(true).open(&nodo).ok()?;
    // SAFETY: the libva functions are called with the signatures of <va/va.h> (libva 2), the
    // display is only used between vaInitialize and vaTerminate, and the file outlives it.
    unsafe { preguntar(&archivo) }
}

unsafe fn preguntar(archivo: &File) -> Option<Decodifica> {
    unsafe {
        let va = Library::new("libva.so.2").ok()?;
        let va_drm = Library::new("libva-drm.so.2").ok()?;
        let get_display: libloading::Symbol<unsafe extern "C" fn(c_int) -> VaDisplay> =
            va_drm.get(b"vaGetDisplayDRM\0").ok()?;
        let initialize: libloading::Symbol<
            unsafe extern "C" fn(VaDisplay, *mut c_int, *mut c_int) -> VaStatus,
        > = va.get(b"vaInitialize\0").ok()?;
        let terminate: libloading::Symbol<unsafe extern "C" fn(VaDisplay) -> VaStatus> =
            va.get(b"vaTerminate\0").ok()?;
        let max_entrypoints: libloading::Symbol<unsafe extern "C" fn(VaDisplay) -> c_int> =
            va.get(b"vaMaxNumEntrypoints\0").ok()?;
        let query_entrypoints: libloading::Symbol<
            unsafe extern "C" fn(VaDisplay, c_int, *mut c_int, *mut c_int) -> VaStatus,
        > = va.get(b"vaQueryConfigEntrypoints\0").ok()?;
        let create_config: libloading::Symbol<
            unsafe extern "C" fn(
                VaDisplay,
                c_int,
                c_int,
                *mut c_void,
                c_int,
                *mut c_uint,
            ) -> VaStatus,
        > = va.get(b"vaCreateConfig\0").ok()?;
        let destroy_config: libloading::Symbol<
            unsafe extern "C" fn(VaDisplay, c_uint) -> VaStatus,
        > = va.get(b"vaDestroyConfig\0").ok()?;
        let query_attributes: libloading::Symbol<
            unsafe extern "C" fn(VaDisplay, c_uint, *mut VaSurfaceAttrib, *mut c_uint) -> VaStatus,
        > = va.get(b"vaQuerySurfaceAttributes\0").ok()?;

        let display = get_display(archivo.as_raw_fd());
        if display.is_null() {
            return None;
        }
        // Without these libva writes "libva info: ..." lines to stderr on every start.
        type Aviso = unsafe extern "C" fn(VaDisplay, *mut c_void, *mut c_void) -> *mut c_void;
        for nombre in [&b"vaSetInfoCallback\0"[..], &b"vaSetErrorCallback\0"[..]] {
            if let Ok(poner) = va.get::<Aviso>(nombre) {
                poner(display, std::ptr::null_mut(), std::ptr::null_mut());
            }
        }
        let (mut mayor, mut menor) = (0, 0);
        if initialize(display, &mut mayor, &mut menor) != VA_STATUS_SUCCESS {
            return None;
        }

        // The largest picture `perfil` decodes, in the heights the rules know.
        let hasta = |perfil: c_int| -> Option<u32> {
            let cuantos = max_entrypoints(display).max(0) as usize;
            let mut puntos = vec![0 as c_int; cuantos.max(1)];
            let mut n: c_int = 0;
            if query_entrypoints(display, perfil, puntos.as_mut_ptr(), &mut n) != VA_STATUS_SUCCESS
                || !puntos[..(n.max(0) as usize).min(puntos.len())].contains(&VA_ENTRYPOINT_VLD)
            {
                return None;
            }
            let mut config: c_uint = 0;
            if create_config(
                display,
                perfil,
                VA_ENTRYPOINT_VLD,
                std::ptr::null_mut(),
                0,
                &mut config,
            ) != VA_STATUS_SUCCESS
            {
                return None;
            }
            // First how many attributes there are, then the attributes.
            let mut cuantos: c_uint = 0;
            let mut atributos = Vec::new();
            if query_attributes(display, config, std::ptr::null_mut(), &mut cuantos)
                == VA_STATUS_SUCCESS
                && cuantos > 0
            {
                atributos = vec![
                    VaSurfaceAttrib {
                        tipo: 0,
                        flags: 0,
                        tipo_valor: 0,
                        valor: VaValor {
                            puntero: std::ptr::null_mut()
                        },
                    };
                    cuantos as usize
                ];
                if query_attributes(display, config, atributos.as_mut_ptr(), &mut cuantos)
                    != VA_STATUS_SUCCESS
                {
                    atributos.clear();
                }
                atributos.truncate(cuantos as usize);
            }
            destroy_config(display, config);
            let maximo = |tipo: c_uint| {
                atributos
                    .iter()
                    .find(|a| a.tipo == tipo)
                    .map(|a| a.valor.entero.max(0) as u32)
            };
            match (
                maximo(VA_SURFACE_ATTRIB_MAX_WIDTH),
                maximo(VA_SURFACE_ATTRIB_MAX_HEIGHT),
            ) {
                (Some(ancho), Some(alto)) => lineas(ancho, alto),
                // The driver decodes it but does not say up to what size: what every decoder
                // of these codecs takes.
                _ => Some(1080),
            }
        };
        let d = Decodifica {
            h264: hasta(VA_PROFILE_H264_HIGH),
            hevc: hasta(VA_PROFILE_HEVC_MAIN),
            hevc10: hasta(VA_PROFILE_HEVC_MAIN10),
        };
        terminate(display);
        Some(d)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn las_alturas_que_conocen_las_reglas() {
        assert_eq!(lineas(4096, 4096), Some(2160));
        assert_eq!(lineas(7680, 4320), Some(2160));
        assert_eq!(lineas(3840, 2160), Some(2160));
        // 4K wide but not 4K tall is not 4K.
        assert_eq!(lineas(4096, 2048), Some(1080));
        assert_eq!(lineas(1920, 1088), Some(1080));
        assert_eq!(lineas(1280, 720), Some(720));
        assert_eq!(lineas(720, 576), None);
    }

    #[test]
    fn el_atributo_mide_lo_que_en_libva() {
        // sizeof(VASurfaceAttrib) on 64-bit Linux: 4 + 4 + (4 + padding + 8).
        assert_eq!(std::mem::size_of::<VaSurfaceAttrib>(), 24);
        assert_eq!(std::mem::offset_of!(VaSurfaceAttrib, valor), 16);
    }

    /// On a PC with a GPU this prints what it decodes; without one (CI) it is `None`. Either
    /// way it must not crash.
    #[test]
    fn preguntar_no_rompe() {
        for tarjeta in 0..4 {
            println!("card{tarjeta}: {:?}", decodifica(tarjeta));
        }
    }
}
