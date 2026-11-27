// SPDX-License-Identifier: AGPL-3.0-only
//! D3D11-NV12-Staging-Download für den Virtual-Cam-Feed.
//!
//! Im D3D11VA-Raw-Pfad ([`FrameMemory::D3d11Texture`]) lebt der dekodierte
//! Frame als NV12-Array-Textur auf dem GPU-Sink-Device. Der Kamera-Feed
//! braucht die Bytes im Systemspeicher: Staging-Textur (CPU-READ) +
//! `CopySubresourceRegion` des Array-Slices (Extra: in D3D11 ist Subresource
//! `arrayIndex` der GANZE Slice mit Y und UV — es gibt keinen Subresource pro
//! Plane) + EIN `Map` (UV liegt hinter den Y-Zeilen) + zeilenweises Kopieren.
//!
//! Der Immediate-Context wird parallel vom Sink-Render-Thread (Draw) und
//! FFmpeg (Decode) genutzt — das Device läuft mit `SetMultithreadProtected(1)`
//! (chiaki-render gpu_sink::sys, gleiches Argument wie beim Decode), D3D11
//! serialisiert die Aufrufe intern. Die Kopie läuft synchron im Media-Thread;
//! die Surface gilt bis zum nächsten Decode (DecodedFrame-Vertrag).

use std::os::raw::c_void;

use windows::core::Interface as _;
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_CPU_ACCESS_READ,
    D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_NV12, DXGI_FORMAT_P010};

/// Besitzer der Staging-Textur (Dimensionen des Dekoder-Outputs, einmalig
/// erzeugt und über die Session wiederverwendet). `Drop` released die vom
/// Sink übernommenen +1-Referenzen (GpuSinkHandle::d3d11_*_addref-Vertrag).
pub struct D3d11Nv12Downloader {
    _device: ID3D11Device,
    context: ID3D11DeviceContext,
    staging: Option<ID3D11Texture2D>,
    width: u32,
    height: u32,
}

unsafe impl Send for D3d11Nv12Downloader {}

impl D3d11Nv12Downloader {
    /// Übernimmt die +1-Referenzen des Sinks (Adoption ohne zusätzliches
    /// AddRef — die Pointer stammen von `d3d11_device_addref`/`…_context_addref`).
    pub fn new(
        device_ptr: *mut c_void,
        context_ptr: *mut c_void,
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        if device_ptr.is_null() || context_ptr.is_null() {
            return Err("D3D11-Download: Device/Context ist null".into());
        }
        if width == 0 || height == 0 || width % 2 != 0 || height % 2 != 0 {
            return Err(format!("D3D11-Download: ungültige Dimensionen {width}x{height}"));
        }
        let device = unsafe { ID3D11Device::from_raw(device_ptr as *mut _) };
        let context = unsafe { ID3D11DeviceContext::from_raw(context_ptr as *mut _) };
        // Staging-Textur (CPU-READ) einmalig — Dimensionen stehen beim
        // Session-Start fest (Dekoder-Output ändert sich nicht mid-stream).
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_NV12,
            SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut staging: Option<ID3D11Texture2D> = None;
        unsafe {
            device
                .CreateTexture2D(&desc, None, Some(&mut staging))
                .map_err(|e| format!("D3D11-Download: Staging-Textur fehlgeschlagen: {e}"))?;
        }
        staging
            .as_ref()
            .ok_or_else(|| "D3D11-Download: CreateTexture2D lieferte keine Textur".to_string())?;
        Ok(D3d11Nv12Downloader {
            _device: device,
            context,
            staging,
            width,
            height,
        })
    }

    fn staging_texture(&self) -> Result<&ID3D11Texture2D, String> {
        Ok(self.staging.as_ref().expect("Staging-Textur im Konstruktor erzeugt"))
    }

    /// Kopiert die NV12-Planes der Decoded-Textur in zwei Host-Buffer
    /// (`out_y` = w*h, `out_uv` = w*h/2, gepackt ohne Stride).
    ///
    /// # Safety
    /// `src_texture` muss eine gültige NV12-Array-Textur (Dekoder-Output,
    /// gleiches Device) sein; `subresource_base` = Array-Index des Frames
    /// (Extra: der ganze Slice, Y und UV). Die Surface bleibt bis zum nächsten Decode gültig —
    /// der Aufrufer kopiert synchron im Decode-Loop.
    pub unsafe fn download(
        &mut self,
        src_texture: *mut c_void,
        subresource_base: u32,
        out_y: &mut Vec<u8>,
        out_uv: &mut Vec<u8>,
    ) -> Result<(), String> {
        if src_texture.is_null() {
            return Err("D3D11-Download: Quelltextur ist null".into());
        }
        // Extra (arreglo): tomar prestado el puntero COM. El cast anterior
        // (`&*(ptr as *const ID3D11Texture2D)`) leía el objeto COM como si fuera el envoltorio
        // de Rust: D3D recibía un puntero falso y la copia no hacía nada.
        let src = ID3D11Texture2D::from_raw_borrowed(&src_texture)
            .ok_or_else(|| "D3D11-Download: Quelltextur ist null".to_string())?;
        let (w, h) = (self.width as usize, self.height as usize);
        // Extra (arreglo): con NV12 D3D11 solo copia subrecursos enteros, y la superficie del
        // decodificador está alineada (p. ej. 1088 filas): la textura de lectura tiene que
        // medir lo mismo que ella; luego se leen solo las w×h del video.
        let mut sd = D3D11_TEXTURE2D_DESC::default();
        src.GetDesc(&mut sd);
        if sd.Width < self.width || sd.Height < self.height {
            return Err(format!(
                "D3D11-Download: Quelltextur {}x{} kleiner als {}x{}",
                sd.Width, sd.Height, self.width, self.height
            ));
        }
        let mut cd = D3D11_TEXTURE2D_DESC::default();
        self.staging_texture()?.GetDesc(&mut cd);
        // Extra: con HDR (HEVC Main10) la superficie es P010: la de lectura también.
        if (cd.Width, cd.Height, cd.Format) != (sd.Width, sd.Height, sd.Format) {
            cd.Width = sd.Width;
            cd.Height = sd.Height;
            cd.Format = if sd.Format == DXGI_FORMAT_P010 { DXGI_FORMAT_P010 } else { DXGI_FORMAT_NV12 };
            let mut nueva: Option<ID3D11Texture2D> = None;
            self._device
                .CreateTexture2D(&cd, None, Some(&mut nueva))
                .map_err(|e| format!("D3D11-Download: Staging-Textur fehlgeschlagen: {e}"))?;
            self.staging = nueva;
        }
        let staging = self.staging_texture()?;
        let alto_superficie = sd.Height as usize;
        // Extra: P010 lleva 2 bytes por muestra (10 bits arriba): se toma el byte alto → NV12 de
        // 8 bits (los valores siguen en PQ si el video es HDR10).
        let bytes = if sd.Format == DXGI_FORMAT_P010 { 2 } else { 1 };
        let copiar_fila = |dst: &mut [u8], src: &[u8]| {
            if bytes == 1 {
                dst.copy_from_slice(&src[..dst.len()]);
            } else {
                for (i, d) in dst.iter_mut().enumerate() {
                    *d = src[2 * i + 1];
                }
            }
        };

        // Extra (arreglo): el slice entero (Y y UV) en UNA copia. Antes se copiaban «planos»
        // `base` y `base+1` (no existen en D3D11) a una textura más chica: la copia no hacía
        // nada y `Map(1)` fallaba con E_INVALIDARG (visto en una RTX 5070 Ti).
        self.context.CopySubresourceRegion(staging, 0, 0, 0, 0, src, subresource_base, None);

        out_y.clear();
        out_y.resize(w * h, 0);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        self.context
            .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
            .map_err(|e| format!("D3D11-Download: Map(Y) fehlgeschlagen: {e}"))?;
        let src_rows = std::slice::from_raw_parts(mapped.pData as *const u8, mapped.RowPitch as usize * h);
        for row in 0..h {
            let start = row * mapped.RowPitch as usize;
            copiar_fila(&mut out_y[row * w..(row + 1) * w], &src_rows[start..start + w * bytes]);
        }

        // Extra: UV va en el mismo Map, después de TODAS las filas de Y de la superficie
        // (alineada), con el mismo RowPitch.
        out_uv.clear();
        out_uv.resize(w * h / 2, 0);
        let uv_rows = std::slice::from_raw_parts(
            (mapped.pData as *const u8).add(mapped.RowPitch as usize * alto_superficie),
            mapped.RowPitch as usize * (h / 2),
        );
        for row in 0..h / 2 {
            let start = row * mapped.RowPitch as usize;
            copiar_fila(&mut out_uv[row * w..(row + 1) * w], &uv_rows[start..start + w * bytes]);
        }
        self.context.Unmap(staging, 0);
        Ok(())
    }
}

impl Drop for D3d11Nv12Downloader {
    fn drop(&mut self) {
        // Referenz-Vertrag: Device/Context sind die vom Sink addref'ten
        // +1-Referenzen — from_raw adoptiert sie, Drop released genau diese.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_null_fehler_sauber() {
        assert!(D3d11Nv12Downloader::new(std::ptr::null_mut(), std::ptr::null_mut(), 1280, 720)
            .is_err());
    }

    #[test]
    fn neue_ungerade_dimensionen_fehler() {
        assert!(D3d11Nv12Downloader::new(std::ptr::null_mut(), std::ptr::null_mut(), 1281, 720)
            .is_err());
    }
}
