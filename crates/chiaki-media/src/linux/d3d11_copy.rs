// SPDX-License-Identifier: AGPL-3.0-only
// Extra: Axolot en Linux.
//! Descarga NV12 de una textura D3D11: en Linux no hay D3D11. Misma API que en Windows, pero
//! [`D3d11Nv12Downloader::new`] siempre falla; quien la usa (el feed de la cámara virtual) se
//! queda con los fotogramas en memoria de la CPU.

use std::os::raw::c_void;

/// En Linux nunca llega a existir (ver [`D3d11Nv12Downloader::new`]).
pub struct D3d11Nv12Downloader {
    _no_construible: (),
}

impl D3d11Nv12Downloader {
    /// Siempre `Err`: no hay D3D11 en Linux.
    pub fn new(
        _device_ptr: *mut c_void,
        _context_ptr: *mut c_void,
        _width: u32,
        _height: u32,
    ) -> Result<Self, String> {
        Err("D3D11 download: not available on this platform".into())
    }

    /// No se puede llamar: no hay forma de crear un [`D3d11Nv12Downloader`] en Linux.
    ///
    /// # Safety
    /// Igual que en Windows (sin efecto aquí).
    pub unsafe fn download(
        &mut self,
        _src_texture: *mut c_void,
        _subresource_base: u32,
        _out_y: &mut Vec<u8>,
        _out_uv: &mut Vec<u8>,
    ) -> Result<(), String> {
        Err("D3D11 download: not available on this platform".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nunca_se_crea() {
        assert!(
            D3d11Nv12Downloader::new(std::ptr::null_mut(), std::ptr::null_mut(), 1280, 720)
                .is_err()
        );
    }
}
