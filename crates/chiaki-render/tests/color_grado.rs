// SPDX-License-Identifier: AGPL-3.0-only
// Extra: prueba de Axolot.
//! El color de Ajustes en el sombreador NV12 del sink: saturación, temperatura, LUT 3D (.cube)
//! y FXAA, dibujando de verdad en la GPU.
//!
//! `cargo test -p chiaki-render --test color_grado -- --ignored --nocapture`
#![cfg(windows)]

use std::sync::Arc;

use chiaki_media::colorimetria::{self, Colorimetria, Matriz};
use chiaki_media::lut::Cubo;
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

/// Dibuja un NV12 de LADO×LADO con el sombreador del sink (como `draw_and_present`: constantes
/// de color y LUT) en una textura BGRA8 del mismo tamaño y devuelve todos los píxeles (R, G, B).
fn dibujar(
    dev: &ID3D11Device,
    ctx: &ID3D11DeviceContext,
    shaders: &sys::Shaders,
    luma: &[u8],
    croma: &[u8],
) -> Vec<[i32; 3]> {
    let fuente = sys::create_nv12_texture(dev, LADO, LADO).unwrap();
    // SAFETY: planos del tamaño de la textura; mismo hilo.
    unsafe {
        sys::update_nv12(
            ctx,
            &fuente.texture,
            luma,
            LADO as usize,
            croma,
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
        let mut k = sys::constantes_color();
        k[9] = 0.0; // sin tramado: valores exactos
        let lut = sys::vista_lut(dev, shaders);
        k[18] = lut.as_ref().map_or(0.0, |(_, tam)| *tam as f32);
        ctx.UpdateSubresource(&shaders.color_cb, 0, None, k.as_ptr().cast(), 0, 0);
        ctx.PSSetConstantBuffers(1, Some(&[Some(shaders.color_cb.clone())]));
        ctx.PSSetShaderResources(2, Some(&[lut.map(|(v, _)| v)]));
        ctx.PSSetSamplers(1, Some(&[Some(shaders.sampler.clone())]));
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
        let mut px = Vec::with_capacity((LADO * LADO) as usize);
        for y in 0..LADO as usize {
            for x in 0..LADO as usize {
                let i = m.RowPitch as usize * y + x * 4;
                px.push([
                    i32::from(*p.add(i + 2)),
                    i32::from(*p.add(i + 1)),
                    i32::from(*p.add(i)),
                ]);
            }
        }
        ctx.Unmap(&s, 0);
        px
    }
}

/// Un solo color en toda la imagen.
fn liso(y: u8, cb: u8, cr: u8) -> (Vec<u8>, Vec<u8>) {
    let luma = vec![y; (LADO * LADO) as usize];
    let croma = std::iter::repeat_n([cb, cr], (LADO * LADO / 4) as usize)
        .flatten()
        .collect();
    (luma, croma)
}

fn centro(px: &[[i32; 3]]) -> [i32; 3] {
    px[(LADO * LADO / 2 + LADO / 2) as usize]
}

fn luma(c: [i32; 3]) -> f64 {
    0.2126 * f64::from(c[0]) + 0.7152 * f64::from(c[1]) + 0.0722 * f64::from(c[2])
}

/// Todo en una prueba: los ajustes son globales del sink.
#[test]
#[ignore = "necesita una GPU"]
fn saturacion_temperatura_lut_y_fxaa() {
    let (dev, ctx) = dispositivo();
    let shaders = sys::create_shaders(&dev).unwrap();
    colorimetria::anotar(Colorimetria {
        matriz: Matriz::Bt709,
        completo: true,
        pq: false,
    });
    sys::set_ajuste(0.0, 1.0, 1.0);
    sys::set_viveza(0.0);
    let (rojo_y, rojo_c) = liso(90, 100, 200);

    // Sin nada: el color como llega.
    sys::set_grado(1.0, 0.0, false);
    sys::set_lut(None, 1.0);
    let original = centro(&dibujar(&dev, &ctx, &shaders, &rojo_y, &rojo_c));
    assert!(original[0] > original[2] + 50, "rojizo: {original:?}");

    // Saturación 0: gris con la misma luma.
    sys::set_grado(0.0, 0.0, false);
    let gris = centro(&dibujar(&dev, &ctx, &shaders, &rojo_y, &rojo_c));
    assert!((gris[0] - gris[1]).abs() <= 1 && (gris[1] - gris[2]).abs() <= 1, "{gris:?}");
    assert!((luma(gris) - luma(original)).abs() < 2.0, "{gris:?} vs {original:?}");

    // Temperatura: un gris medio se vuelve cálido o frío con la misma luma.
    let (gris_y, gris_c) = liso(128, 128, 128);
    sys::set_grado(1.0, 1.0, false);
    let calido = centro(&dibujar(&dev, &ctx, &shaders, &gris_y, &gris_c));
    sys::set_grado(1.0, -1.0, false);
    let frio = centro(&dibujar(&dev, &ctx, &shaders, &gris_y, &gris_c));
    assert!(calido[0] > calido[2] + 20, "cálido: {calido:?}");
    assert!(frio[2] > frio[0] + 20, "frío: {frio:?}");
    assert!((luma(calido) - 128.0).abs() < 2.0 && (luma(frio) - 128.0).abs() < 2.0);

    // LUT que invierte: entera y a medias.
    sys::set_grado(1.0, 0.0, false);
    let mut invertir = Cubo::identidad(17);
    for c in &mut invertir.datos {
        *c = [1.0 - c[0], 1.0 - c[1], 1.0 - c[2]];
    }
    let invertir = Arc::new(invertir);
    sys::set_lut(Some(Arc::clone(&invertir)), 1.0);
    let inv = centro(&dibujar(&dev, &ctx, &shaders, &rojo_y, &rojo_c));
    for k in 0..3 {
        assert!((inv[k] - (255 - original[k])).abs() <= 2, "{inv:?} vs {original:?}");
    }
    sys::set_lut(Some(Arc::clone(&invertir)), 0.5);
    let medio = centro(&dibujar(&dev, &ctx, &shaders, &rojo_y, &rojo_c));
    assert!(medio.iter().all(|v| (v - 128).abs() <= 2), "a medias: {medio:?}");
    // Una identidad deja todo igual.
    sys::set_lut(Some(Arc::new(Cubo::identidad(33))), 1.0);
    let ident = centro(&dibujar(&dev, &ctx, &shaders, &rojo_y, &rojo_c));
    for k in 0..3 {
        assert!((ident[k] - original[k]).abs() <= 1, "{ident:?} vs {original:?}");
    }
    sys::set_lut(None, 1.0);

    // FXAA: una escalera a 45° (negro/blanco) gana grises en el borde; lo liso no cambia.
    let mut esc = vec![0u8; (LADO * LADO) as usize];
    for y in 0..LADO {
        for x in 0..LADO {
            esc[(y * LADO + x) as usize] = if x > y { 235 } else { 16 };
        }
    }
    let (_, croma_gris) = liso(0, 128, 128);
    let intermedios = |px: &[[i32; 3]]| px.iter().filter(|c| c[1] > 30 && c[1] < 225).count();
    let sin = dibujar(&dev, &ctx, &shaders, &esc, &croma_gris);
    sys::set_grado(1.0, 0.0, true);
    let con = dibujar(&dev, &ctx, &shaders, &esc, &croma_gris);
    let liso_con = centro(&dibujar(&dev, &ctx, &shaders, &gris_y, &gris_c));
    sys::set_grado(1.0, 0.0, false);
    eprintln!(
        "grises en el borde: {} sin FXAA, {} con FXAA",
        intermedios(&sin),
        intermedios(&con)
    );
    assert!(intermedios(&con) > intermedios(&sin) + LADO as usize / 2);
    // Lejos del borde, igual.
    assert_eq!(con[(LADO * 5 + 50) as usize], sin[(LADO * 5 + 50) as usize]);
    assert_eq!(con[(LADO * 50 + 5) as usize], sin[(LADO * 50 + 5) as usize]);
    assert!(liso_con.iter().all(|v| (v - 128).abs() <= 1), "liso con FXAA: {liso_con:?}");
}
