// SPDX-License-Identifier: AGPL-3.0-only
// Extra: prueba de Axolot.
//! El HDR de la PS5 por el camino principal: HEVC Main10 con PQ (HDR10) → FFmpeg con D3D11VA
//! (superficies P010) → la textura P010 del sink → los sombreadores HDR10: tal cual en una
//! swapchain HDR10 y con tone mapping en una SDR. También la cámara virtual (8 bits).
//!
//! Se genera un HEVC de 10 bits gris a ~100 nits (con el `ffmpeg.exe` de `CHIAKI_FFMPEG_DIR`).
//!
//! `cargo test -p chiaki-render --test hdr10 -- --ignored --nocapture`
#![cfg(windows)]

use std::path::PathBuf;
use std::process::Command;

use chiaki_core::Codec;
use chiaki_media::decoder::DecoderOpts;
use chiaki_media::{Decoder, FrameMemory, HwBackend};
use chiaki_render::gpu_sink::sys;
use windows::core::Interface;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter, IDXGIFactory1};

const W: u32 = 320;
const H: u32 = 180;
/// ~100 nits: PQ 0,508 → luma de 10 bits de rango de TV: 64 + 0,508 × 876 ≈ 509.
const Y10: u32 = 509;

fn hevc_pq() -> Option<Vec<u8>> {
    let dir = std::env::var_os("CHIAKI_FFMPEG_DIR").map(PathBuf::from)?;
    let exe = dir.join("ffmpeg.exe");
    if !exe.exists() {
        eprintln!("sin ffmpeg.exe en CHIAKI_FFMPEG_DIR");
        return None;
    }
    let salida = std::env::temp_dir().join(format!("axolot-hdr10-{}.hevc", std::process::id()));
    let ok = Command::new(exe)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("color=c=black:s={W}x{H}:r=60:d=1"))
        .args([
            "-vf",
            &format!("format=yuv420p10le,geq=lum={Y10}:cb=512:cr=512"),
            "-frames:v",
            "20",
            "-c:v",
            "libx265",
            "-pix_fmt",
            "yuv420p10le",
            "-x265-params",
            "log-level=error:bframes=0:keyint=10:lossless=1:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:range=limited",
            "-color_primaries",
            "bt2020",
            "-color_trc",
            "smpte2084",
            "-colorspace",
            "bt2020nc",
            "-f",
            "hevc",
        ])
        .arg(&salida)
        .status()
        .ok()?
        .success();
    if !ok {
        return None;
    }
    let v = std::fs::read(&salida).ok();
    let _ = std::fs::remove_file(&salida);
    v
}

/// Unidades de acceso HEVC (Annex-B): una por NAL de imagen (tipos 0–31, un corte por imagen),
/// con los NAL sin imagen (VPS, SPS, PPS, SEI) que vienen antes.
fn unidades(flujo: &[u8]) -> Vec<Vec<u8>> {
    let mut inicios = Vec::new();
    let mut i = 0;
    while i + 3 < flujo.len() {
        if flujo[i] == 0 && flujo[i + 1] == 0 && flujo[i + 2] == 1 {
            let ini = if i > 0 && flujo[i - 1] == 0 { i - 1 } else { i };
            inicios.push((ini, (flujo[i + 3] >> 1) & 0x3f));
            i += 3;
        } else {
            i += 1;
        }
    }
    let mut au = Vec::new();
    let mut actual: Vec<u8> = Vec::new();
    for (k, &(ini, tipo)) in inicios.iter().enumerate() {
        let fin = inicios.get(k + 1).map_or(flujo.len(), |n| n.0);
        actual.extend_from_slice(&flujo[ini..fin]);
        if tipo < 32 {
            au.push(std::mem::take(&mut actual));
        }
    }
    au
}

fn dispositivo() -> (ID3D11Device, ID3D11DeviceContext, String) {
    let info = chiaki_nvidia::adaptador::preferido();
    // SAFETY: enumeración DXGI y creación de dispositivo estándar.
    unsafe {
        let mut adaptador: Option<IDXGIAdapter> = None;
        if let Some(i) = &info {
            let f: IDXGIFactory1 = CreateDXGIFactory1().unwrap();
            let mut k = 0;
            while let Ok(a) = f.EnumAdapters1(k) {
                let d = a.GetDesc1().unwrap();
                if (d.AdapterLuid.LowPart, d.AdapterLuid.HighPart) == i.luid {
                    adaptador = Some(a.cast().unwrap());
                    break;
                }
                k += 1;
            }
        }
        let tipo = if adaptador.is_some() {
            D3D_DRIVER_TYPE_UNKNOWN
        } else {
            D3D_DRIVER_TYPE_HARDWARE
        };
        let (mut d, mut c) = (None, None);
        D3D11CreateDevice(
            adaptador.as_ref(),
            tipo,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut d),
            None,
            Some(&mut c),
        )
        .unwrap();
        let (d, c) = (d.unwrap(), c.unwrap());
        let mt: ID3D11Multithread = c.cast().unwrap();
        let _ = mt.SetMultithreadProtected(true);
        (d, c, info.map(|i| i.nombre).unwrap_or_default())
    }
}

/// Copia de lectura de una textura y el puntero a sus bytes (`f` los recibe con el paso).
fn leer<R>(
    dev: &ID3D11Device,
    ctx: &ID3D11DeviceContext,
    t: &ID3D11Texture2D,
    f: impl FnOnce(*const u8, usize) -> R,
) -> R {
    // SAFETY: lectura estándar por una textura de copia.
    unsafe {
        let mut d = D3D11_TEXTURE2D_DESC::default();
        t.GetDesc(&mut d);
        d.Usage = D3D11_USAGE_STAGING;
        d.BindFlags = 0;
        d.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        d.MiscFlags = 0;
        let mut s = None;
        dev.CreateTexture2D(&d, None, Some(&mut s)).unwrap();
        let s = s.unwrap();
        ctx.CopyResource(&s, t);
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(&s, 0, D3D11_MAP_READ, 0, Some(&mut m)).unwrap();
        let r = f(m.pData as *const u8, m.RowPitch as usize);
        ctx.Unmap(&s, 0);
        r
    }
}

/// Dibuja la textura P010 con un sombreador HDR del sink en una textura del formato dado y
/// devuelve el píxel del centro (4 bytes).
fn dibujar(
    dev: &ID3D11Device,
    ctx: &ID3D11DeviceContext,
    fuente: &sys::Nv12Texture,
    ps: &ID3D11PixelShader,
    shaders: &sys::Shaders,
    formato: DXGI_FORMAT,
) -> u32 {
    // SAFETY: dibujo estándar en una textura propia, mismo hilo.
    unsafe {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: 64,
            Height: 64,
            MipLevels: 1,
            ArraySize: 1,
            Format: formato,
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
        dev.CreateRenderTargetView(&rt, None, Some(&mut rtv))
            .unwrap();
        let k = sys::constantes_hdr(true);
        ctx.UpdateSubresource(&shaders.hdr_cb, 0, None, k.as_ptr().cast(), 0, 0);
        ctx.PSSetConstantBuffers(2, Some(&[Some(shaders.hdr_cb.clone())]));
        ctx.OMSetRenderTargets(Some(&[rtv]), None);
        ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
            Width: 64.0,
            Height: 64.0,
            MaxDepth: 1.0,
            ..Default::default()
        }]));
        ctx.IASetPrimitiveTopology(
            windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
        );
        ctx.VSSetShader(&shaders.vs, None);
        ctx.PSSetShader(ps, None);
        ctx.PSSetSamplers(0, Some(&[Some(shaders.sampler.clone())]));
        ctx.PSSetShaderResources(
            0,
            Some(&[Some(fuente.srv_y.clone()), Some(fuente.srv_uv.clone())]),
        );
        ctx.Draw(3, 0);
        leer(dev, ctx, &rt, |p, paso| {
            let i = paso * 32 + 32 * 4;
            u32::from_le_bytes([*p.add(i), *p.add(i + 1), *p.add(i + 2), *p.add(i + 3)])
        })
    }
}

#[test]
#[ignore = "necesita una GPU con D3D11VA de HEVC Main10 y CHIAKI_FFMPEG_DIR con ffmpeg.exe"]
fn hdr10_de_la_consola_por_d3d11va() {
    let Some(flujo) = hevc_pq() else {
        eprintln!("no se pudo generar el HEVC de prueba");
        return;
    };
    let aus = unidades(&flujo);
    assert!(aus.len() >= 15, "unidades: {}", aus.len());
    let (dev, ctx, nombre) = dispositivo();
    eprintln!("GPU: {nombre}");
    let opts = DecoderOpts {
        raw_hw_output: true,
        d3d11_device: dev.clone().into_raw(),
        d3d11_device_context: ctx.clone().into_raw(),
    };
    let mut dec =
        Decoder::new_opts(Codec::H265Hdr, HwBackend::D3D11Va, 60, opts).expect("decodificador");
    assert_eq!(dec.used_hw_backend(), Some(HwBackend::D3D11Va));
    let mut propia: Option<sys::Nv12Texture> = None;
    let mut cam: Option<chiaki_media::d3d11_copy::D3d11Nv12Downloader> = None;
    let (mut cam_y, mut cam_uv) = (Vec::new(), Vec::new());
    let mut n = 0;
    for au in &aus {
        let Some(f) = dec.decode_packet(au).expect("decode") else {
            continue;
        };
        let FrameMemory::D3d11Texture {
            texture,
            subresource,
        } = f.memory
        else {
            panic!("el fotograma no quedó en la GPU");
        };
        // SAFETY: la textura del decodificador vive hasta el siguiente decode.
        let src = unsafe { ID3D11Texture2D::from_raw_borrowed(&texture) }.unwrap();
        let mut d = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: textura viva.
        unsafe { src.GetDesc(&mut d) };
        assert_eq!(d.Format, DXGI_FORMAT_P010, "la superficie no es P010");
        let c = chiaki_media::colorimetria::actual();
        assert!(c.pq, "la colorimetría no anotó PQ: {c:?}");
        assert_eq!(c.matriz, chiaki_media::colorimetria::Matriz::Bt2020);
        let propia = propia
            .get_or_insert_with(|| sys::create_p010_texture(&dev, f.width, f.height).unwrap());
        // SAFETY: mismo dispositivo y formato; este hilo es el único que usa el contexto.
        unsafe { sys::copy_d3d11_nv12(&ctx, src, subresource, &propia.texture) };
        let y = leer(&dev, &ctx, &propia.texture, |p, paso| {
            // SAFETY: dentro de la copia de lectura (luma de 16 bits por muestra).
            let i = paso * (H as usize / 2) + W as usize;
            u16::from_le_bytes(unsafe { [*p.add(i), *p.add(i + 1)] }) >> 6
        });
        assert!(
            (i32::from(y) - Y10 as i32).abs() <= 2,
            "luma de 10 bits: {y} (esperado {Y10})"
        );
        // La cámara virtual baja 8 bits (el byte alto de cada muestra).
        let cam = cam.get_or_insert_with(|| {
            chiaki_media::d3d11_copy::D3d11Nv12Downloader::new(
                dev.clone().into_raw(),
                ctx.clone().into_raw(),
                f.width,
                f.height,
            )
            .unwrap()
        });
        // SAFETY: textura viva del mismo dispositivo hasta el siguiente decode.
        unsafe { cam.download(texture, subresource, &mut cam_y, &mut cam_uv) }.unwrap();
        let cy = i32::from(cam_y[(H / 2 * W + W / 2) as usize]);
        assert!((cy - (Y10 as i32 >> 2)).abs() <= 2, "cámara: {cy}");
        assert!((i32::from(cam_uv[(H / 4 * W + W / 2) as usize]) - 128).abs() <= 2);
        n += 1;
    }
    eprintln!("{n} fotogramas HDR10 decodificados en P010");
    assert!(n >= 15, "pocos fotogramas: {n}");

    let propia = propia.unwrap();
    let shaders = sys::create_shaders(&dev).expect("sombreadores");
    // HDR10 tal cual: el mismo nivel PQ en 10 bits de rango completo (509 → ≈ 520).
    let v = dibujar(
        &dev,
        &ctx,
        &propia,
        &shaders.ps_p010_pq,
        &shaders,
        DXGI_FORMAT_R10G10B10A2_UNORM,
    );
    let (r, g, b) = (v & 0x3ff, (v >> 10) & 0x3ff, (v >> 20) & 0x3ff);
    eprintln!("HDR10: R {r} G {g} B {b} (esperado ≈ 520)");
    for c in [r, g, b] {
        assert!((515..=525).contains(&c), "PQ cambiado: {c}");
    }
    // SDR con tone mapping: 100 nits de 203 de blanco (lineal 0,49, bajo la rodilla) → sRGB
    // ≈ 186 de 255; gris sigue gris.
    let v = dibujar(
        &dev,
        &ctx,
        &propia,
        &shaders.ps_p010_sdr,
        &shaders,
        DXGI_FORMAT_B8G8R8A8_UNORM,
    );
    let (b, g, r) = (v & 0xff, (v >> 8) & 0xff, (v >> 16) & 0xff);
    eprintln!("SDR: R {r} G {g} B {b} (esperado ≈ 186)");
    for c in [r, g, b] {
        assert!((182..=190).contains(&c), "tone mapping: {c}");
    }
}

/// Sin D3D11VA (decodificación por software): el HDR10 llega en NV12 de 8 bits con los valores
/// aún en PQ, y la colorimetría lo anota para que el sink lo dibuje como HDR10.
#[test]
#[ignore = "necesita CHIAKI_FFMPEG_DIR con ffmpeg.exe"]
fn hdr10_por_cpu_en_nv12() {
    let Some(flujo) = hevc_pq() else {
        eprintln!("no se pudo generar el HEVC de prueba");
        return;
    };
    let mut dec = Decoder::new(Codec::H265Hdr, HwBackend::None, 60).expect("decodificador");
    let mut n = 0;
    for au in unidades(&flujo) {
        let Some(f) = dec.decode_packet(&au).expect("decode") else {
            continue;
        };
        let (y, uv) = f.nv12_cpu_planes().expect("fotograma en la RAM");
        let (ys, uvs) = (f.planes[0].stride, f.planes[1].stride);
        let cy = i32::from(y[ys * (H as usize / 2) + W as usize / 2]);
        let cu = i32::from(uv[uvs * (H as usize / 4) + W as usize / 2]);
        assert!((cy - (Y10 as i32 >> 2)).abs() <= 2, "luma de 8 bits: {cy}");
        assert!((cu - 128).abs() <= 2, "croma: {cu}");
        assert!(chiaki_media::colorimetria::actual().pq);
        n += 1;
    }
    eprintln!("{n} fotogramas HDR10 por CPU en NV12");
    assert!(n >= 15, "pocos fotogramas: {n}");
}
