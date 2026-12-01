// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: módulo nuevo de Axolot.
//! Para pruebas y medidas (sin ventana): un dispositivo D3D11 sin pantalla, subir un cuadro RGBA
//! a la entrada del [`Escalador`], leer texturas y un video sintético «como de juego».

use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0,
    D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE, IDXGIAdapter, IDXGIFactory6,
};

use crate::Escalador;

/// D3D11 sin ventana en la GPU de alto rendimiento (la dedicada si hay una integrada también).
pub fn d3d11() -> windows::core::Result<ID3D11Device> {
    // SAFETY: creación estándar de fábrica y dispositivo, sin ventana ni swapchain.
    unsafe {
        let adaptador: Option<IDXGIAdapter> = CreateDXGIFactory1::<IDXGIFactory6>()
            .and_then(|f| f.EnumAdapterByGpuPreference(0, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE))
            .ok();
        let tipo = if adaptador.is_some() {
            D3D_DRIVER_TYPE_UNKNOWN
        } else {
            D3D_DRIVER_TYPE_HARDWARE
        };
        let mut d = None;
        D3D11CreateDevice(
            adaptador.as_ref(),
            tipo,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&mut d),
            None,
            None,
        )?;
        d.ok_or_else(windows::core::Error::empty)
    }
}

/// Sube `rgba` (filas sin relleno, `ancho` píxeles) a la entrada del escalador.
pub fn subir(e: &Escalador, rgba: &[u8], ancho: u32) {
    if let Some(tex) = e.textura_entrada() {
        subir_a(e.contexto11(), tex, rgba, ancho);
    }
}

/// Sube `rgba` (filas sin relleno, `ancho` píxeles) a `tex` (RGBA8 `DEFAULT` de ese contexto).
pub fn subir_a(ctx: &ID3D11DeviceContext, tex: &ID3D11Texture2D, rgba: &[u8], ancho: u32) {
    // SAFETY: textura DEFAULT del mismo dispositivo; `rgba` cubre ancho × alto × 4.
    unsafe { ctx.UpdateSubresource(tex, 0, None, rgba.as_ptr().cast(), ancho * 4, 0) };
}

/// Copia `tex` (de `bytes` por píxel) a la CPU: (datos sin relleno, ancho, alto).
pub fn leer(
    disp: &ID3D11Device,
    ctx: &ID3D11DeviceContext,
    tex: &ID3D11Texture2D,
    bytes: usize,
) -> windows::core::Result<(Vec<u8>, u32, u32)> {
    // SAFETY: copia a una textura de lectura del mismo tamaño y formato.
    unsafe {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        tex.GetDesc(&mut desc);
        let copia_desc = D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            ..desc
        };
        let mut copia = None;
        disp.CreateTexture2D(&copia_desc, None, Some(&mut copia))?;
        let copia: ID3D11Texture2D = copia.ok_or_else(windows::core::Error::empty)?;
        ctx.CopyResource(&copia, tex);
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(&copia, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
        let fila = desc.Width as usize * bytes;
        let mut v = Vec::with_capacity(fila * desc.Height as usize);
        for y in 0..desc.Height as usize {
            v.extend_from_slice(std::slice::from_raw_parts(
                m.pData.cast::<u8>().add(y * m.RowPitch as usize),
                fila,
            ));
        }
        ctx.Unmap(&copia, 0);
        Ok((v, desc.Width, desc.Height))
    }
}

/// Medio flotante (IEEE 754 binary16) a `f32`.
pub fn f16(h: u16) -> f32 {
    let s = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let e = i32::from((h >> 10) & 0x1f);
    let m = f32::from(h & 0x3ff);
    s * match e {
        0 => m * 2f32.powi(-24),
        31 => f32::INFINITY,
        _ => (1.0 + m / 1024.0) * 2f32.powi(e - 15),
    }
}

/// Luma 0–1 «como de juego» en el punto (`fx`, `fy`) de la escena: ondas de varias frecuencias
/// y un tablero de bordes duros.
fn escena(fx: f32, fy: f32) -> f32 {
    let ondas = 0.5
        + 0.22 * (fx * 0.031 + fy * 0.017).sin()
        + 0.14 * (fx * 0.11 - fy * 0.093).sin()
        + 0.08 * (fx * 0.37 + fy * 0.29).sin();
    let tablero = if ((fx / 48.0).floor() + (fy / 48.0).floor()) as i64 % 2 == 0 {
        0.12
    } else {
        -0.12
    };
    (ondas + tablero).clamp(0.0, 1.0)
}

/// Cuadro RGBA de prueba: la escena desplazada (`dx`, `dy`) píxeles, con un HUD quieto arriba a
/// la izquierda (rayas finas que no se mueven). `escala`: píxeles de la escena por píxel del
/// cuadro (2 = el mismo contenido a la mitad de resolución, con promedio 2×2).
pub fn patron(ancho: u32, alto: u32, dx: f32, dy: f32, escala: u32) -> Vec<u8> {
    let mut v = Vec::with_capacity((ancho * alto * 4) as usize);
    let k = escala.max(1);
    for y in 0..alto {
        for x in 0..ancho {
            let mut l = 0.0;
            for sy in 0..k {
                for sx in 0..k {
                    let (px, py) = (x * k + sx, y * k + sy);
                    let hud = px < ancho * k / 6 && py < alto * k / 10;
                    l += if hud {
                        if (px / 3 + py / 5) % 2 == 0 { 0.95 } else { 0.1 }
                    } else {
                        escena(px as f32 - dx * k as f32, py as f32 - dy * k as f32)
                    };
                }
            }
            l /= (k * k) as f32;
            let r = (l * 255.0) as u8;
            let g = ((l * 0.8 + 0.1) * 255.0) as u8;
            let b = (((1.0 - l) * 0.6 + 0.2) * 255.0) as u8;
            v.extend_from_slice(&[r, g, b, 255]);
        }
    }
    v
}
