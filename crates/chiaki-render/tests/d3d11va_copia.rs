// SPDX-License-Identifier: AGPL-3.0-only
// Extra: prueba de Axolot.
//! El camino principal de Remote Play: FFmpeg decodifica con D3D11VA en un arreglo de texturas
//! NV12 y el sink copia el corte de cada fotograma a su textura ([`sys::copy_d3d11_nv12`]).
//!
//! Se genera un H.264 donde cada fotograma tiene otro brillo (con el `ffmpeg.exe` de
//! `CHIAKI_FFMPEG_DIR`), se decodifica en la GPU de verdad y se comprueba que cada copia es el
//! fotograma que toca, con su luma **y** su croma.
//!
//! `cargo test -p chiaki-render --test d3d11va_copia -- --ignored --nocapture`
#![cfg(windows)]

use std::path::PathBuf;
use std::process::Command;

use chiaki_core::Codec;
use chiaki_media::decoder::DecoderOpts;
use chiaki_media::{Decoder, FrameMemory, HwBackend};
use chiaki_render::gpu_sink::sys;
use windows::core::Interface;
use windows::Win32::Foundation::{HMODULE, LUID};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter, IDXGIFactory1};

const W: u32 = 320;
const H: u32 = 180;
const CUADROS: u32 = 90;

/// Brillo (luma) del fotograma `n` y su croma Cb: cambian en cada fotograma.
fn esperado(n: u32) -> (i32, i32) {
    (40 + ((n * 7) % 160) as i32, 90 + ((n * 11) % 70) as i32)
}

fn h264() -> Option<Vec<u8>> {
    let dir = std::env::var_os("CHIAKI_FFMPEG_DIR").map(PathBuf::from)?;
    let exe = dir.join("ffmpeg.exe");
    if !exe.exists() {
        eprintln!("sin ffmpeg.exe en CHIAKI_FFMPEG_DIR");
        return None;
    }
    let salida = std::env::temp_dir().join(format!("axolot-d3d11va-{}.h264", std::process::id()));
    // geq: luma y croma constantes por fotograma, distintos en cada uno (N = número de cuadro).
    let filtro = "geq=lum='40+mod(N*7\\,160)':cb='90+mod(N*11\\,70)':cr=128,format=yuv420p";
    let ok = Command::new(exe)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("color=c=black:s={W}x{H}:r=60:d=2"))
        .args(["-vf", filtro, "-frames:v", &CUADROS.to_string()])
        .args([
            "-c:v", "libx264", "-bf", "0", "-g", "30", "-qp", "8", "-threads", "1",
        ])
        .args(["-tune", "zerolatency", "-f", "h264"])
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

/// Unidades de acceso de un flujo Annex-B: una por cada NAL de imagen (tipos 1 y 5), con los
/// NAL sin imagen (SPS, PPS, SEI) que vienen antes.
fn unidades(flujo: &[u8]) -> Vec<Vec<u8>> {
    let mut inicios = Vec::new();
    let mut i = 0;
    while i + 3 < flujo.len() {
        if flujo[i] == 0 && flujo[i + 1] == 0 && flujo[i + 2] == 1 {
            let ini = if i > 0 && flujo[i - 1] == 0 { i - 1 } else { i };
            inicios.push((ini, flujo[i + 3] & 0x1f));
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
        if tipo == 1 || tipo == 5 {
            au.push(std::mem::take(&mut actual));
        }
    }
    au
}

fn dispositivo() -> (ID3D11Device, ID3D11DeviceContext, String) {
    // La misma GPU que el sink (alto rendimiento).
    let info = chiaki_nvidia::adaptador::preferido();
    // SAFETY: enumeración DXGI y creación de dispositivo estándar.
    unsafe {
        let mut adaptador: Option<IDXGIAdapter> = None;
        if let Some(i) = &info {
            let f: IDXGIFactory1 = CreateDXGIFactory1().unwrap();
            let luid = LUID {
                LowPart: i.luid.0,
                HighPart: i.luid.1,
            };
            let mut k = 0;
            while let Ok(a) = f.EnumAdapters1(k) {
                let d = a.GetDesc1().unwrap();
                if d.AdapterLuid.LowPart == luid.LowPart && d.AdapterLuid.HighPart == luid.HighPart
                {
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

/// Luma y Cb del centro de una textura NV12 (copia de lectura).
fn centro(dev: &ID3D11Device, ctx: &ID3D11DeviceContext, t: &ID3D11Texture2D) -> (i32, i32) {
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
        let b = m.pData as *const u8;
        let p = m.RowPitch as usize;
        let y = *b.add(p * (H as usize / 2) + W as usize / 2);
        // Croma tras las H filas de luma; Cb en los bytes pares.
        let cb = *b.add(p * (H as usize + H as usize / 4) + W as usize / 2);
        ctx.Unmap(&s, 0);
        (i32::from(y), i32::from(cb))
    }
}

#[test]
#[ignore = "necesita una GPU con D3D11VA y CHIAKI_FFMPEG_DIR con ffmpeg.exe"]
fn cada_copia_es_el_fotograma_que_toca() {
    let Some(flujo) = h264() else {
        eprintln!("no se pudo generar el H.264 de prueba");
        return;
    };
    let aus = unidades(&flujo);
    assert!(aus.len() >= CUADROS as usize - 1, "unidades: {}", aus.len());
    let (dev, ctx, nombre) = dispositivo();
    eprintln!("GPU: {nombre}");
    let opts = DecoderOpts {
        raw_hw_output: true,
        // FFmpeg suelta el dispositivo y el contexto al terminar: se le da una referencia propia.
        d3d11_device: dev.clone().into_raw(),
        d3d11_device_context: ctx.clone().into_raw(),
    };
    let mut dec =
        Decoder::new_opts(Codec::H264, HwBackend::D3D11Va, 60, opts).expect("decodificador");
    assert_eq!(
        dec.used_hw_backend(),
        Some(HwBackend::D3D11Va),
        "no usó D3D11VA"
    );
    let mut dst: Option<sys::Nv12Texture> = None;
    let mut cam: Option<chiaki_media::d3d11_copy::D3d11Nv12Downloader> = None;
    let (mut cam_y, mut cam_uv) = (Vec::new(), Vec::new());
    let mut cam_malos = 0;
    let mut n = 0u32;
    let mut malos = Vec::new();
    let mut indices = std::collections::BTreeSet::new();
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
        indices.insert(subresource);
        // SAFETY: la textura del decodificador vive hasta el siguiente decode.
        let src = unsafe { ID3D11Texture2D::from_raw_borrowed(&texture) }.unwrap();
        // Como el sink: la textura propia mide lo que el video (180 filas), no la superficie
        // del decodificador, que FFmpeg alinea (192): se copia solo la parte visible.
        let dst = dst.get_or_insert_with(|| {
            let mut d = D3D11_TEXTURE2D_DESC::default();
            // SAFETY: textura viva.
            unsafe { src.GetDesc(&mut d) };
            eprintln!(
                "superficie del decodificador: {}×{} (arreglo de {}); video {}×{}",
                d.Width, d.Height, d.ArraySize, f.width, f.height
            );
            sys::create_nv12_texture(&dev, f.width, f.height).unwrap()
        });
        // SAFETY: mismo dispositivo; este hilo es el único que usa el contexto.
        unsafe { sys::copy_d3d11_nv12(&ctx, src, subresource, &dst.texture) };
        let (y, cb) = centro(&dev, &ctx, &dst.texture);
        // La cámara virtual (OBS) baja el mismo fotograma a la RAM, con el tamaño del video.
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
        match unsafe { cam.download(texture, subresource, &mut cam_y, &mut cam_uv) } {
            Ok(()) => {
                let cy = i32::from(cam_y[(H / 2 * W + W / 2) as usize]);
                let ccb = i32::from(cam_uv[(H / 4 * W + W / 2) as usize]);
                let (ey, ecb) = esperado(n);
                if (cy - ey).abs() > 4 || (ccb - ecb).abs() > 4 {
                    cam_malos += 1;
                }
            }
            Err(e) => {
                if cam_malos == 0 {
                    eprintln!("cámara virtual: {e}");
                }
                cam_malos += 1;
            }
        }
        let (ey, ecb) = esperado(n);
        if (y - ey).abs() > 4 || (cb - ecb).abs() > 4 {
            malos.push((n, subresource, (y, cb), (ey, ecb)));
        }
        n += 1;
    }
    eprintln!(
        "{n} fotogramas decodificados; índices del arreglo usados: {:?}",
        indices
    );
    for m in malos.iter().take(8) {
        eprintln!(
            "MAL fotograma {} (índice {}): leído {:?}, esperado {:?}",
            m.0, m.1, m.2, m.3
        );
    }
    assert!(n >= CUADROS - 4, "pocos fotogramas: {n}");
    assert!(
        indices.len() > 1,
        "el decodificador no usó varios cortes del arreglo"
    );
    eprintln!("cámara virtual: {cam_malos} de {n} mal");
    assert!(
        malos.is_empty(),
        "{} de {n} copias no son el fotograma que toca",
        malos.len()
    );
    assert_eq!(
        cam_malos, 0,
        "la cámara virtual no bajó bien los fotogramas"
    );
}

/// La subida por CPU (modo de prueba, decodificación por software): Y y UV llegan bien, con
/// los planos pegados (como `NV12Frame`) o separados y con otro paso.
#[test]
#[ignore = "necesita una GPU"]
fn subida_cpu_nv12_con_color() {
    let (dev, ctx, nombre) = dispositivo();
    eprintln!("GPU: {nombre}");
    let (w, h) = (W, H);
    let t = sys::create_nv12_texture(&dev, w, h).unwrap();
    // Pegados, como NV12Frame (Y y después UV en un solo Vec).
    let mut v = vec![77u8; (w * h) as usize];
    v.extend(std::iter::repeat_n(150u8, (w * h / 2) as usize));
    let (y, uv) = v.split_at((w * h) as usize);
    // SAFETY: planos del tamaño de la textura; mismo hilo.
    unsafe { sys::update_nv12(&ctx, &t.texture, y, w as usize, uv, w as usize, w, h) }.unwrap();
    assert_eq!(centro(&dev, &ctx, &t.texture), (77, 150), "planos pegados");
    // Separados y con paso mayor que el ancho.
    let paso = w as usize + 64;
    let y = vec![33u8; paso * h as usize];
    let uv = vec![200u8; paso * (h / 2) as usize];
    unsafe { sys::update_nv12(&ctx, &t.texture, &y, paso, &uv, paso, w, h) }.unwrap();
    assert_eq!(
        centro(&dev, &ctx, &t.texture),
        (33, 200),
        "planos separados"
    );
}
