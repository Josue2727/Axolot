// SPDX-License-Identifier: AGPL-3.0-only
// Extra: pruebas de Axolot.
//! Pruebas en una GPU NVIDIA de verdad (ignoradas por defecto):
//! `cargo test -p chiaki-nvidia --test gpu -- --ignored --nocapture --test-threads 1`.
//!
//! El driver no avisa si aplicó la superresolución: se comprueba comparando la imagen con y
//! sin la extensión. Si la NVIDIA App la tiene apagada, las dos salen iguales y la prueba lo
//! dice (sin fallar: no es un error de Axolot). El driver la aplica a un solo video a la vez:
//! con otro programa usando VSR (Axolot transmitiendo, un video en el navegador) estas pruebas
//! no la reciben y las que exigen que actúe fallan.
#![cfg(windows)]

use core::ffi::c_void;

use chiaki_nvidia::adaptador;
use chiaki_nvidia::rtx::{self, Color, Config, Formato, RtxVideo};
use windows::core::Interface;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::IDXGIAdapter;

fn nvidia() -> Option<(ID3D11Device, ID3D11DeviceContext)> {
    let (raw, info) = adaptador::adaptador_preferido()?;
    // SAFETY: el puntero trae una referencia para nosotros.
    let a = unsafe { IDXGIAdapter::from_raw(raw) };
    if !info.es_nvidia() {
        eprintln!("la GPU preferida no es NVIDIA: {info:?}");
        return None;
    }
    eprintln!("GPU: {} (driver {})", info.nombre, info.driver());
    let (mut d, mut c) = (None, None);
    // SAFETY: creación estándar de dispositivo en el adaptador elegido.
    unsafe {
        D3D11CreateDevice(
            &a,
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut d),
            None,
            Some(&mut c),
        )
        .ok()?;
    }
    Some((d?, c?))
}

/// NV12 con una «placa de zonas» (anillos cada vez más finos): detalle de todas las frecuencias.
fn nv12_detalle(dev: &ID3D11Device, w: u32, h: u32) -> ID3D11Texture2D {
    let mut datos = vec![128u8; (w * h * 3 / 2) as usize];
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (x as f32 - cx, y as f32 - cy);
            let v = 128.0 + 90.0 * ((dx * dx + dy * dy) * 0.0009).sin();
            datos[(y * w + x) as usize] = v as u8;
        }
    }
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_NV12,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        // Como las superficies de D3D11VA: sin DECODER (o RENDER_TARGET) no hay vista de entrada.
        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_DECODER.0) as u32,
        ..Default::default()
    };
    let ini = D3D11_SUBRESOURCE_DATA {
        pSysMem: datos.as_ptr().cast(),
        SysMemPitch: w,
        SysMemSlicePitch: 0,
    };
    let mut t = None;
    // SAFETY: los datos viven durante la llamada y tienen el tamaño NV12 de w×h.
    unsafe {
        dev.CreateTexture2D(&desc, Some(&ini), Some(&mut t))
            .unwrap()
    };
    t.unwrap()
}

/// Copia una textura a la CPU: filas de `ancho × 4` bytes.
fn leer(dev: &ID3D11Device, ctx: &ID3D11DeviceContext, raw: *mut c_void) -> (u32, u32, Vec<u8>) {
    // SAFETY: textura viva (la salida del procesador), prestada.
    let tex = unsafe { ID3D11Texture2D::from_raw_borrowed(&raw) }.unwrap();
    let mut d = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: lectura estándar por una textura de copia.
    unsafe {
        tex.GetDesc(&mut d);
        d.Usage = D3D11_USAGE_STAGING;
        d.BindFlags = 0;
        d.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut s = None;
        dev.CreateTexture2D(&d, None, Some(&mut s)).unwrap();
        let s = s.unwrap();
        ctx.CopyResource(&s, tex);
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(&s, 0, D3D11_MAP_READ, 0, Some(&mut m)).unwrap();
        let mut v = Vec::with_capacity((d.Width * d.Height * 4) as usize);
        for y in 0..d.Height {
            let fila = std::slice::from_raw_parts(
                m.pData.cast::<u8>().add(m.RowPitch as usize * y as usize),
                d.Width as usize * 4,
            );
            v.extend_from_slice(fila);
        }
        ctx.Unmap(&s, 0);
        (d.Width, d.Height, v)
    }
}

/// Tiempo real, en ms, desde que se encola `f` hasta que la GPU lo termina. Las marcas de
/// tiempo del contexto no sirven aquí: la superresolución del driver corre fuera de ellas.
fn tiempo_gpu(dev: &ID3D11Device, ctx: &ID3D11DeviceContext, mut f: impl FnMut()) -> f64 {
    let mut q = None;
    // SAFETY: descripción en la pila.
    unsafe {
        dev.CreateQuery(
            &D3D11_QUERY_DESC {
                Query: D3D11_QUERY_EVENT,
                MiscFlags: 0,
            },
            Some(&mut q),
        )
        .unwrap()
    };
    let q = q.unwrap();
    // SAFETY: consulta propia; GetData con un BOOL de salida.
    let esperar = || unsafe {
        ctx.End(&q);
        ctx.Flush();
        let mut hecho = windows::core::BOOL(0);
        while ctx
            .GetData(
                &q,
                Some((&mut hecho as *mut windows::core::BOOL).cast()),
                4,
                0,
            )
            .map(|()| !hecho.as_bool())
            .unwrap_or(true)
        {
            std::hint::spin_loop();
        }
    };
    esperar(); // GPU libre antes de medir.
    let t = std::time::Instant::now();
    f();
    esperar();
    t.elapsed().as_secs_f64() * 1000.0
}

/// Cuánto «detalle» hay: suma de diferencias entre vecinos de la luma aproximada.
fn detalle(w: u32, h: u32, bgra: &[u8]) -> f64 {
    let l = |x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        f64::from(bgra[i]) * 0.07 + f64::from(bgra[i + 1]) * 0.72 + f64::from(bgra[i + 2]) * 0.21
    };
    let mut s = 0.0;
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            s += (l(x + 1, y) - l(x - 1, y)).abs() + (l(x, y + 1) - l(x, y - 1)).abs();
        }
    }
    s / f64::from((w - 2) * (h - 2))
}

#[test]
#[ignore = "necesita una GeForce RTX con driver 530+"]
fn superresolucion_actua_y_cuanto_cuesta() {
    let Some((dev, ctx)) = nvidia() else { return };
    // SAFETY: dispositivo vivo de este hilo.
    let s = unsafe { rtx::soporte(dev.as_raw()) }.expect("soporte");
    eprintln!("soporte: {s:?}");
    assert!(
        s.superresolucion,
        "el driver no tiene RTX Video Super Resolution"
    );

    // 720p → 1440p y 1080p → 4K (Remote Play y capturadora en un monitor 4K).
    for ((w, h), (sw, sh)) in [
        ((1280u32, 720u32), (2560u32, 1440u32)),
        ((1920, 1080), (3840, 2160)),
    ] {
        let entrada = nv12_detalle(&dev, w, h);
        let mut salidas = Vec::new();
        for vsr in [false, true] {
            let cfg = Config {
                entrada: (w, h),
                salida: (sw, sh),
                formato: Formato::Nv12,
                color: Color::Bt709Limitado,
                superresolucion: vsr,
                hdr: false,
            };
            // SAFETY: dispositivo NVIDIA vivo; mismo hilo.
            let mut r = unsafe { RtxVideo::nuevo(dev.as_raw(), cfg) }.expect("RtxVideo");
            assert_eq!(r.superresolucion(), vsr);
            // Calentar (el primer Blt con VSR carga el modelo del driver).
            for _ in 0..5 {
                unsafe { r.procesar(entrada.as_raw(), 0) }.expect("procesar");
            }
            let mut ms: Vec<f64> = (0..20)
                .map(|_| {
                    tiempo_gpu(&dev, &ctx, || {
                        unsafe { r.procesar(entrada.as_raw(), 0) }.unwrap()
                    })
                })
                .collect();
            ms.sort_by(f64::total_cmp);
            let (ow, oh, px) = leer(&dev, &ctx, r.textura_salida());
            assert_eq!((ow, oh), (sw, sh));
            let d = detalle(ow, oh, &px);
            eprintln!(
                "{h}p → {sh}p {}: GPU mediana {:.2} ms, detalle {d:.2}",
                if vsr {
                    "con VSR"
                } else {
                    "sin VSR (escalado normal)"
                },
                ms[ms.len() / 2]
            );
            salidas.push((px, d));
        }
        let dif: f64 = salidas[0]
            .0
            .iter()
            .zip(&salidas[1].0)
            .map(|(a, b)| f64::from(a.abs_diff(*b)))
            .sum::<f64>()
            / salidas[0].0.len() as f64;
        eprintln!("diferencia media con y sin VSR: {dif:.3} niveles");
        if dif < 0.05 {
            eprintln!(
            "AVISO: las dos imágenes son iguales: la superresolución está apagada en la NVIDIA \
             App (Sistema → Video → RTX Video Super Resolution) o el driver no la aplicó."
        );
        } else {
            eprintln!("RTX Video Super Resolution ACTÚA (la imagen cambia).");
        }
    }
}

#[test]
#[ignore = "necesita una GeForce RTX con driver 545+"]
fn hdr_da_pq_en_10_bits() {
    let Some((dev, ctx)) = nvidia() else { return };
    let s = unsafe { rtx::soporte(dev.as_raw()) }.expect("soporte");
    if !s.hdr {
        eprintln!("el driver no tiene RTX Video HDR");
        return;
    }
    let (w, h) = (1920u32, 1080u32);
    let entrada = nv12_detalle(&dev, w, h);
    let cfg = Config {
        entrada: (w, h),
        salida: (w, h),
        formato: Formato::Nv12,
        color: Color::Bt709Limitado,
        superresolucion: false,
        hdr: true,
    };
    let mut r = unsafe { RtxVideo::nuevo(dev.as_raw(), cfg) }.expect("RtxVideo HDR");
    for _ in 0..3 {
        unsafe { r.procesar(entrada.as_raw(), 0) }.expect("procesar");
    }
    let ms = tiempo_gpu(&dev, &ctx, || {
        unsafe { r.procesar(entrada.as_raw(), 0) }.unwrap()
    });
    let (_, _, px) = leer(&dev, &ctx, r.textura_salida());
    // R10G10B10A2: R en los bits 0-9.
    let mut max = 0u32;
    let mut suma = 0u64;
    for p in px.as_chunks::<4>().0 {
        let v = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
        let g = (v >> 10) & 0x3ff;
        max = max.max(g);
        suma += u64::from(g);
    }
    let media = suma as f64 / (px.len() / 4) as f64;
    let nits = |c: f64| {
        // PQ (SMPTE ST 2084) → nits.
        let e = (c / 1023.0).powf(1.0 / 78.84375);
        let v = ((e - 0.8359375).max(0.0) / (18.851_562_5 - 18.6875 * e)).powf(1.0 / 0.159_301_76);
        v * 10_000.0
    };
    eprintln!(
        "1080p SDR → HDR10: GPU {ms:.2} ms; verde máximo {max} (≈{:.0} nits), medio {media:.0} (≈{:.0} nits)",
        nits(f64::from(max)),
        nits(media)
    );
    // Algo de imagen (no negro) y valores de PQ plausibles.
    assert!(max > 300, "salida casi negra: {max}");
}

/// BGRA con la misma placa de zonas (lo que usa el visor de capturadora: RGB ya convertido).
fn bgra_detalle(dev: &ID3D11Device, w: u32, h: u32) -> ID3D11Texture2D {
    let mut datos = vec![255u8; (w * h * 4) as usize];
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (x as f32 - cx, y as f32 - cy);
            let v = (128.0 + 90.0 * ((dx * dx + dy * dy) * 0.0009).sin()) as u8;
            let i = ((y * w + x) * 4) as usize;
            datos[i..i + 3].copy_from_slice(&[v, v, v]);
        }
    }
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        // Como las imágenes RGB del visor: dibujables y legibles.
        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
        ..Default::default()
    };
    let ini = D3D11_SUBRESOURCE_DATA {
        pSysMem: datos.as_ptr().cast(),
        SysMemPitch: w * 4,
        SysMemSlicePitch: 0,
    };
    let mut t = None;
    // SAFETY: los datos viven durante la llamada y tienen w×h×4 bytes.
    unsafe {
        dev.CreateTexture2D(&desc, Some(&ini), Some(&mut t))
            .unwrap()
    };
    t.unwrap()
}

/// El visor de capturadora entrega RGB: la superresolución también tiene que actuar ahí.
#[test]
#[ignore = "necesita una GeForce RTX con driver 530+"]
fn superresolucion_con_entrada_rgb() {
    let Some((dev, ctx)) = nvidia() else { return };
    let entrada = bgra_detalle(&dev, 1920, 1080);
    let mut salidas = Vec::new();
    for vsr in [false, true] {
        let cfg = Config {
            entrada: (1920, 1080),
            salida: (3840, 2160),
            formato: Formato::Bgra,
            color: Color::Bt709Limitado,
            superresolucion: vsr,
            hdr: false,
        };
        let mut r = unsafe { RtxVideo::nuevo(dev.as_raw(), cfg) }.expect("RtxVideo BGRA");
        for _ in 0..3 {
            unsafe { r.procesar(entrada.as_raw(), 0) }.expect("procesar");
        }
        let (w, h, px) = leer(&dev, &ctx, r.textura_salida());
        let d = detalle(w, h, &px);
        eprintln!(
            "BGRA 1080p → 4K {}: detalle {d:.2}",
            if vsr { "con VSR" } else { "sin VSR" }
        );
        salidas.push(px);
    }
    let dif: f64 = salidas[0]
        .iter()
        .zip(&salidas[1])
        .map(|(a, b)| f64::from(a.abs_diff(*b)))
        .sum::<f64>()
        / salidas[0].len() as f64;
    eprintln!("diferencia media con y sin VSR (entrada RGB): {dif:.3} niveles");
    assert!(
        dif > 0.05,
        "con entrada RGB la superresolución no cambió nada"
    );
}

/// El resumen que usa Ajustes (y la configuración automática al abrir Axolot): GPU en uso,
/// RTX Video y si la superresolución actúa de verdad. Mide cuánto suma al arranque.
#[test]
#[ignore = "necesita una GeForce RTX"]
fn resumen_de_esta_pc() {
    let t = std::time::Instant::now();
    let r = chiaki_nvidia::resumen::resumen();
    eprintln!(
        "resumen en {:.0} ms: {:?}",
        t.elapsed().as_secs_f64() * 1000.0,
        r
    );
    if r.es_nvidia() {
        assert!(r.rtx_vsr(), "sin RTX Video Super Resolution");
        assert_eq!(
            r.vsr_actua,
            Some(true),
            "la superresolución no actúa (¿apagada en la NVIDIA App?)"
        );
    }
}

/// HDR10 que ya viene en HDR (P010, PQ/BT.2020, como el HDR de la PS5): pasa por RTX Video a
/// HDR10 (con o sin superresolución) sin TrueHDR, conservando el nivel PQ.
#[test]
#[ignore = "necesita una GeForce RTX con driver 530+"]
fn hdr10_de_entrada_pasa_tal_cual() {
    let Some((dev, ctx)) = nvidia() else { return };
    let (w, h) = (1920u32, 1080u32);
    // Gris a ~100 nits: PQ 0,508 → 10 bits de rango de TV: 64 + 0,508 × 876 ≈ 509. P010 lleva
    // los 10 bits arriba de cada palabra de 16.
    let y10: u16 = 509;
    let mut datos: Vec<u16> = vec![y10 << 6; (w * h) as usize];
    datos.extend(std::iter::repeat_n(512u16 << 6, (w * h / 2) as usize));
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_P010,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_DECODER.0) as u32,
        ..Default::default()
    };
    let ini = D3D11_SUBRESOURCE_DATA {
        pSysMem: datos.as_ptr().cast(),
        SysMemPitch: w * 2,
        SysMemSlicePitch: 0,
    };
    let mut entrada = None;
    // SAFETY: datos P010 de w×h vivos durante la llamada.
    unsafe {
        dev.CreateTexture2D(&desc, Some(&ini), Some(&mut entrada))
            .unwrap()
    };
    let entrada = entrada.unwrap();
    for (salida, vsr) in [((w, h), false), ((w * 2, h * 2), true)] {
        let cfg = Config {
            entrada: (w, h),
            salida,
            formato: Formato::P010,
            color: Color::Bt2020Pq,
            superresolucion: vsr,
            hdr: false,
        };
        assert!(cfg.salida_hdr());
        let mut r = unsafe { RtxVideo::nuevo(dev.as_raw(), cfg) }.expect("RtxVideo P010");
        for _ in 0..2 {
            unsafe { r.procesar(entrada.as_raw(), 0) }.expect("procesar");
        }
        let (_, _, px) = leer(&dev, &ctx, r.textura_salida());
        let v = u32::from_le_bytes([px[0], px[1], px[2], px[3]]);
        let (rr, gg, bb) = (v & 0x3ff, (v >> 10) & 0x3ff, (v >> 20) & 0x3ff);
        eprintln!("P010 PQ → HDR10 (VSR {vsr}): R {rr} G {gg} B {bb} (esperado ≈ 520)");
        for c in [rr, gg, bb] {
            assert!((500..=540).contains(&c), "nivel PQ cambiado: {c}");
        }
    }
}

/// Extra: un dispositivo en la primera Intel del PC (aunque no sea la GPU preferida: en un PC con
/// una dedicada, la integrada).
fn intel() -> Option<(ID3D11Device, ID3D11DeviceContext)> {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1};
    // SAFETY: enumeración DXGI estándar y creación de dispositivo en el adaptador elegido.
    unsafe {
        let f: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let mut i = 0;
        let a: IDXGIAdapter1 = loop {
            let a = f.EnumAdapters1(i).ok()?;
            i += 1;
            let d = a.GetDesc1().ok()?;
            if d.VendorId == adaptador::INTEL {
                let nombre = String::from_utf16_lossy(&d.Description);
                eprintln!("GPU: {}", nombre.trim_end_matches('\0'));
                break a;
            }
        };
        let (mut d, mut c) = (None, None);
        D3D11CreateDevice(
            &a,
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut d),
            None,
            Some(&mut c),
        )
        .ok()?;
        Some((d?, c?))
    }
}

/// Extra: la superresolución de Intel en una Arc o una integrada Xe: la acepta, cambia la imagen
/// y cuánto cuesta. Sin Intel no hace nada.
/// `cargo test -p chiaki-nvidia --test gpu intel -- --ignored --nocapture`.
#[test]
#[ignore = "necesita una GPU Intel (Arc o integrada Xe)"]
fn intel_superresolucion_actua_y_cuanto_cuesta() {
    let Some((dev, ctx)) = intel() else {
        eprintln!("sin GPU Intel");
        return;
    };
    // SAFETY: dispositivo vivo de este hilo.
    let s = unsafe { rtx::soporte(dev.as_raw()) }.expect("soporte");
    eprintln!("soporte: {s:?}");
    assert_eq!(s.fabricante, rtx::Fabricante::Intel);
    assert!(!s.hdr);
    // SAFETY: lo mismo.
    let actua = unsafe { rtx::superresolucion_actua(dev.as_raw()) }.expect("superresolucion_actua");
    eprintln!("¿actúa? {actua}");
    // HDR no: error claro, sin pánico.
    let cfg_hdr = Config {
        entrada: (1280, 720),
        salida: (1920, 1080),
        formato: Formato::Nv12,
        color: Color::Bt709Limitado,
        superresolucion: true,
        hdr: true,
    };
    // SAFETY: lo mismo.
    assert!(unsafe { RtxVideo::nuevo(dev.as_raw(), cfg_hdr) }.is_err());
    for ((w, h), (sw, sh)) in [
        ((1280u32, 720u32), (2560u32, 1440u32)),
        ((1920, 1080), (3840, 2160)),
    ] {
        let entrada = nv12_detalle(&dev, w, h);
        let mut salidas = Vec::new();
        for vsr in [false, true] {
            let cfg = Config {
                entrada: (w, h),
                salida: (sw, sh),
                formato: Formato::Nv12,
                color: Color::Bt709Limitado,
                superresolucion: vsr,
                hdr: false,
            };
            // SAFETY: dispositivo Intel vivo; mismo hilo.
            let mut r = unsafe { RtxVideo::nuevo(dev.as_raw(), cfg) }.expect("RtxVideo");
            assert_eq!(r.fabricante(), rtx::Fabricante::Intel);
            assert_eq!(r.superresolucion(), vsr);
            for _ in 0..5 {
                unsafe { r.procesar(entrada.as_raw(), 0) }.expect("procesar");
            }
            let mut ms: Vec<f64> = (0..20)
                .map(|_| {
                    tiempo_gpu(&dev, &ctx, || {
                        unsafe { r.procesar(entrada.as_raw(), 0) }.unwrap()
                    })
                })
                .collect();
            ms.sort_by(f64::total_cmp);
            let (ow, oh, px) = leer(&dev, &ctx, r.textura_salida());
            assert_eq!((ow, oh), (sw, sh));
            let d = detalle(ow, oh, &px);
            eprintln!(
                "{h}p → {sh}p {}: GPU mediana {:.2} ms, detalle {d:.2}",
                if vsr { "con la de Intel" } else { "sin ella" },
                ms[ms.len() / 2]
            );
            salidas.push(px);
        }
        let dif: f64 = salidas[0]
            .iter()
            .zip(&salidas[1])
            .map(|(a, b)| f64::from(a.abs_diff(*b)))
            .sum::<f64>()
            / salidas[0].len() as f64;
        eprintln!("diferencia media con y sin ella: {dif:.3} niveles");
    }
}
