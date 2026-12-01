// SPDX-License-Identifier: AGPL-3.0-only
// Extra: prueba de Axolot.
//! El SDR de Remote Play conserva los valores de la consola: el sombreador NV12 del sink pasa
//! de YUV a R'G'B' con la matriz y el rango del stream y escribe esos valores tal cual en una
//! textura BGRA8 (sin sRGB). No hay curvas de transferencia por el medio: si alguien decodificara
//! con `pow(x, 2.4)` y codificara con sRGB (dos curvas que no son inversas), las sombras se
//! oscurecerían (un gris de 26 saldría en 13). Se prueba con grises oscuros, medios y claros y
//! con un color, en BT.601 y BT.709, de TV y completo.
//!
//! `cargo test -p chiaki-render --test sdr_codigos -- --ignored --nocapture`
#![cfg(windows)]

use chiaki_media::colorimetria::{self, Colorimetria, Matriz};
use chiaki_render::gpu_sink::sys;
use windows::core::Interface;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;

const LADO: u32 = 64;

fn dispositivo() -> (ID3D11Device, ID3D11DeviceContext) {
    // SAFETY: creación de dispositivo estándar.
    unsafe {
        let (mut d, mut c) = (None, None);
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut d),
            None,
            Some(&mut c),
        )
        .unwrap();
        let (d, c): (ID3D11Device, ID3D11DeviceContext) = (d.unwrap(), c.unwrap());
        let mt: ID3D11Multithread = c.cast().unwrap();
        let _ = mt.SetMultithreadProtected(true);
        (d, c)
    }
}

/// Dibuja un NV12 de un solo color (`y`, `cb`, `cr`) con el sombreador SDR del sink en una
/// textura BGRA8 y devuelve el píxel del centro como (R, G, B).
fn dibujar(
    dev: &ID3D11Device,
    ctx: &ID3D11DeviceContext,
    shaders: &sys::Shaders,
    (y, cb, cr): (u8, u8, u8),
) -> (i32, i32, i32) {
    let fuente = sys::create_nv12_texture(dev, LADO, LADO).unwrap();
    let luma = vec![y; (LADO * LADO) as usize];
    let croma: Vec<u8> = std::iter::repeat_n([cb, cr], (LADO * LADO / 4) as usize)
        .flatten()
        .collect();
    // SAFETY: planos del tamaño de la textura; mismo hilo.
    unsafe {
        sys::update_nv12(
            ctx,
            &fuente.texture,
            &luma,
            LADO as usize,
            &croma,
            LADO as usize,
            LADO,
            LADO,
        )
    }
    .unwrap();
    // SAFETY: dibujo y lectura estándar en texturas propias, mismo hilo.
    unsafe {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: LADO,
            Height: LADO,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            ..Default::default()
        };
        let mut rt = None;
        dev.CreateTexture2D(&desc, None, Some(&mut rt)).unwrap();
        let rt = rt.unwrap();
        let mut rtv = None;
        dev.CreateRenderTargetView(&rt, None, Some(&mut rtv)).unwrap();
        let k = sys::constantes_color();
        ctx.UpdateSubresource(&shaders.color_cb, 0, None, k.as_ptr().cast(), 0, 0);
        ctx.PSSetConstantBuffers(1, Some(&[Some(shaders.color_cb.clone())]));
        ctx.OMSetRenderTargets(Some(&[rtv]), None);
        ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
            Width: LADO as f32,
            Height: LADO as f32,
            MaxDepth: 1.0,
            ..Default::default()
        }]));
        ctx.IASetPrimitiveTopology(
            windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
        );
        ctx.VSSetShader(&shaders.vs, None);
        ctx.PSSetShader(&shaders.ps_nv12, None);
        ctx.PSSetSamplers(0, Some(&[Some(shaders.sampler.clone())]));
        ctx.PSSetShaderResources(
            0,
            Some(&[Some(fuente.srv_y.clone()), Some(fuente.srv_uv.clone())]),
        );
        ctx.Draw(3, 0);
        // Lectura del centro por una textura de copia.
        let mut d = desc;
        d.Usage = D3D11_USAGE_STAGING;
        d.BindFlags = 0;
        d.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut s = None;
        dev.CreateTexture2D(&d, None, Some(&mut s)).unwrap();
        let s = s.unwrap();
        ctx.CopyResource(&s, &rt);
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(&s, 0, D3D11_MAP_READ, 0, Some(&mut m)).unwrap();
        let p = m.pData as *const u8;
        let i = m.RowPitch as usize * (LADO as usize / 2) + (LADO as usize / 2) * 4;
        // BGRA.
        let px = (
            i32::from(*p.add(i + 2)),
            i32::from(*p.add(i + 1)),
            i32::from(*p.add(i)),
        );
        ctx.Unmap(&s, 0);
        px
    }
}

/// R'G'B' (0–255) de un YUV según la norma, escrito aparte del sombreador.
fn esperado(c: Colorimetria, (y, cb, cr): (u8, u8, u8)) -> (i32, i32, i32) {
    let (kr, kb) = match c.matriz {
        Matriz::Bt601 => (0.299, 0.114),
        Matriz::Bt709 => (0.2126, 0.0722),
        Matriz::Bt2020 => (0.2627, 0.0593),
    };
    let kg = 1.0 - kr - kb;
    let (y, u, v) = if c.completo {
        (
            f64::from(y) / 255.0,
            (f64::from(cb) - 128.0) / 255.0,
            (f64::from(cr) - 128.0) / 255.0,
        )
    } else {
        (
            (f64::from(y) - 16.0) / 219.0,
            (f64::from(cb) - 128.0) / 224.0,
            (f64::from(cr) - 128.0) / 224.0,
        )
    };
    let r = y + 2.0 * (1.0 - kr) * v;
    let g = y - 2.0 * kb * (1.0 - kb) / kg * u - 2.0 * kr * (1.0 - kr) / kg * v;
    let b = y + 2.0 * (1.0 - kb) * u;
    let a = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as i32;
    (a(r), a(g), a(b))
}

#[test]
#[ignore = "necesita una GPU"]
fn el_sdr_conserva_los_valores_de_la_consola() {
    let (dev, ctx) = dispositivo();
    let shaders = sys::create_shaders(&dev).unwrap();
    // Sin ajustes del usuario (brillo 0, contraste 1, gamma 1) ni viveza.
    sys::set_ajuste(0.0, 1.0, 1.0);
    sys::set_viveza(0.0);
    let mut peor = 0;
    for matriz in [Matriz::Bt601, Matriz::Bt709] {
        for completo in [false, true] {
            let c = Colorimetria {
                matriz,
                completo,
                pq: false,
            };
            colorimetria::anotar(c);
            // Grises: el valor de la consola (0–255) en Y del rango que toque.
            for gris in [0u8, 13, 26, 51, 102, 128, 200, 255] {
                let y = if completo {
                    gris
                } else {
                    (16.0 + f64::from(gris) * 219.0 / 255.0).round() as u8
                };
                let px = dibujar(&dev, &ctx, &shaders, (y, 128, 128));
                let g = i32::from(gris);
                let d = (px.0 - g).abs().max((px.1 - g).abs()).max((px.2 - g).abs());
                peor = peor.max(d);
                assert!(
                    d <= 1,
                    "{} {}: gris {gris} salió {px:?}",
                    matriz.nombre(),
                    if completo { "completo" } else { "TV" }
                );
            }
            // Un color: la matriz y el rango, sin curvas por el medio.
            for yuv in [(120u8, 90u8, 170u8), (60, 150, 110)] {
                let px = dibujar(&dev, &ctx, &shaders, yuv);
                let e = esperado(c, yuv);
                let d = (px.0 - e.0).abs().max((px.1 - e.1).abs()).max((px.2 - e.2).abs());
                peor = peor.max(d);
                assert!(
                    d <= 2,
                    "{} {}: {yuv:?} salió {px:?}, esperado {e:?}",
                    matriz.nombre(),
                    if completo { "completo" } else { "TV" }
                );
            }
        }
    }
    eprintln!("diferencia máxima: {peor}/255");
}
