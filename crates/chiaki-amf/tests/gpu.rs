// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Pruebas sobre GPU real con texturas sintéticas.
//!
//! Las marcadas `#[ignore]` necesitan una Radeon con driver (el adaptador AMD se elige por DXGI,
//! fabricante 0x1002): `cargo test --offline -p chiaki-amf -- --ignored --nocapture`.
//! La de WARP corre en cualquier Windows (también en CI sin GPU).
#![cfg(windows)]

use std::time::{Duration, Instant};

use chiaki_amf::{Amf, Error, Formato, Frc, Textura, VideoSr};
use windows::core::Interface;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_UNKNOWN, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Query, ID3D11Texture2D,
    D3D11_BIND_SHADER_RESOURCE, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_QUERY, D3D11_QUERY_DATA_TIMESTAMP_DISJOINT,
    D3D11_QUERY_DESC, D3D11_QUERY_EVENT, D3D11_QUERY_TIMESTAMP, D3D11_QUERY_TIMESTAMP_DISJOINT,
    D3D11_SDK_VERSION, D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
    D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter, IDXGIAdapter1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
};

const AMD: u32 = 0x1002;

struct Gpu {
    dispositivo: ID3D11Device,
    contexto: ID3D11DeviceContext,
    nombre: String,
}

fn crear_dispositivo(adaptador: Option<&IDXGIAdapter1>, nombre: String) -> Gpu {
    let adaptador: Option<IDXGIAdapter> = adaptador.map(|a| a.cast().expect("IDXGIAdapter"));
    let mut dispositivo = None;
    let mut contexto = None;
    let tipo = if adaptador.is_some() {
        D3D_DRIVER_TYPE_UNKNOWN
    } else {
        D3D_DRIVER_TYPE_WARP
    };
    // SAFETY: parámetros válidos; punteros de salida válidos.
    unsafe {
        D3D11CreateDevice(
            adaptador.as_ref(),
            tipo,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&mut dispositivo),
            None,
            Some(&mut contexto),
        )
        .expect("D3D11CreateDevice");
    }
    Gpu {
        dispositivo: dispositivo.unwrap(),
        contexto: contexto.unwrap(),
        nombre,
    }
}

/// Primer adaptador de hardware cuyo fabricante cumple `filtro`.
fn gpu_donde(filtro: impl Fn(u32) -> bool) -> Option<Gpu> {
    // SAFETY: llamadas DXGI estándar.
    unsafe {
        let fabrica: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let mut i = 0;
        while let Ok(adaptador) = fabrica.EnumAdapters1(i) {
            i += 1;
            let desc = adaptador.GetDesc1().ok()?;
            if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 || !filtro(desc.VendorId) {
                continue;
            }
            let fin = desc.Description.iter().position(|&c| c == 0).unwrap_or(128);
            let nombre = String::from_utf16_lossy(&desc.Description[..fin]);
            return Some(crear_dispositivo(Some(&adaptador), nombre));
        }
        None
    }
}

fn gpu_amd() -> Gpu {
    gpu_donde(|v| v == AMD).expect("no hay adaptador AMD (0x1002)")
}

fn textura_bgra(gpu: &Gpu, ancho: u32, alto: u32, pixeles: &[u8]) -> ID3D11Texture2D {
    assert_eq!(pixeles.len(), (ancho * alto * 4) as usize);
    let desc = D3D11_TEXTURE2D_DESC {
        Width: ancho,
        Height: alto,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let datos = D3D11_SUBRESOURCE_DATA {
        pSysMem: pixeles.as_ptr().cast(),
        SysMemPitch: ancho * 4,
        SysMemSlicePitch: 0,
    };
    let mut t = None;
    // SAFETY: descripción y datos válidos.
    unsafe {
        gpu.dispositivo
            .CreateTexture2D(&desc, Some(&datos), Some(&mut t))
            .expect("CreateTexture2D");
    }
    t.unwrap()
}

/// Copia una textura BGRA a CPU: (desc, píxeles BGRA compactos).
fn leer(gpu: &Gpu, raw: *mut core::ffi::c_void) -> (D3D11_TEXTURE2D_DESC, Vec<u8>) {
    // SAFETY: `raw` es un ID3D11Texture2D vivo de este dispositivo.
    unsafe {
        let tex = ID3D11Texture2D::from_raw_borrowed(&raw).expect("textura nula");
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        tex.GetDesc(&mut desc);
        let mut copia_desc = desc;
        copia_desc.Usage = D3D11_USAGE_STAGING;
        copia_desc.BindFlags = 0;
        copia_desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        copia_desc.MiscFlags = 0;
        copia_desc.MipLevels = 1;
        copia_desc.ArraySize = 1;
        let mut copia = None;
        gpu.dispositivo
            .CreateTexture2D(&copia_desc, None, Some(&mut copia))
            .expect("staging");
        let copia = copia.unwrap();
        gpu.contexto
            .CopySubresourceRegion(&copia, 0, 0, 0, 0, tex, 0, None);
        let mut mapa = D3D11_MAPPED_SUBRESOURCE::default();
        gpu.contexto
            .Map(&copia, 0, D3D11_MAP_READ, 0, Some(&mut mapa))
            .expect("Map");
        let fila = (desc.Width * 4) as usize;
        let mut out = vec![0u8; fila * desc.Height as usize];
        for y in 0..desc.Height as usize {
            let origen = (mapa.pData as *const u8).add(y * mapa.RowPitch as usize);
            std::ptr::copy_nonoverlapping(origen, out.as_mut_ptr().add(y * fila), fila);
        }
        gpu.contexto.Unmap(&copia, 0);
        (desc, out)
    }
}

/// Espera a que la GPU termine todo lo encolado hasta ahora.
fn esperar_gpu(gpu: &Gpu, consulta: &ID3D11Query) {
    // SAFETY: consulta de evento válida de este dispositivo.
    unsafe {
        gpu.contexto.End(consulta);
        gpu.contexto.Flush();
        let mut hecho: i32 = 0;
        while gpu
            .contexto
            .GetData(
                consulta,
                Some((&mut hecho as *mut i32).cast()),
                std::mem::size_of::<i32>() as u32,
                0,
            )
            .is_err()
            || hecho == 0
        {
            std::hint::spin_loop();
        }
    }
}

fn consulta(gpu: &Gpu, tipo: D3D11_QUERY) -> ID3D11Query {
    let desc = D3D11_QUERY_DESC {
        Query: tipo,
        MiscFlags: 0,
    };
    let mut q = None;
    // SAFETY: descripción válida.
    unsafe {
        gpu.dispositivo
            .CreateQuery(&desc, Some(&mut q))
            .expect("CreateQuery");
    }
    q.unwrap()
}

fn consulta_evento(gpu: &Gpu) -> ID3D11Query {
    consulta(gpu, D3D11_QUERY_EVENT)
}

/// Lee una consulta esperando a que la GPU la complete (`GetData` da S_FALSE hasta entonces y
/// no escribe nada, así que se espera a que `listo` cambie).
fn leer_consulta<T: Copy>(gpu: &Gpu, q: &ID3D11Query, inicial: T, listo: impl Fn(&T) -> bool) -> T {
    let mut v = inicial;
    loop {
        // SAFETY: `v` tiene el tamaño de los datos de la consulta.
        let r = unsafe {
            gpu.contexto.GetData(
                q,
                Some((&mut v as *mut T).cast()),
                std::mem::size_of::<T>() as u32,
                0,
            )
        };
        if r.is_ok() && listo(&v) {
            return v;
        }
        std::hint::spin_loop();
    }
}

/// Tiempo de GPU de lo que encole `f` en el contexto inmediato (consultas de marca de tiempo).
fn tiempo_gpu<R>(gpu: &Gpu, f: impl FnOnce() -> R) -> (R, Option<Duration>) {
    let disjunto = consulta(gpu, D3D11_QUERY_TIMESTAMP_DISJOINT);
    let (t0, t1) = (
        consulta(gpu, D3D11_QUERY_TIMESTAMP),
        consulta(gpu, D3D11_QUERY_TIMESTAMP),
    );
    // SAFETY: consultas válidas de este dispositivo; contexto inmediato solo en este hilo.
    let r = unsafe {
        gpu.contexto.Begin(&disjunto);
        gpu.contexto.End(&t0);
        let r = f();
        gpu.contexto.End(&t1);
        gpu.contexto.End(&disjunto);
        gpu.contexto.Flush();
        r
    };
    let d = leer_consulta(
        gpu,
        &disjunto,
        D3D11_QUERY_DATA_TIMESTAMP_DISJOINT {
            Frequency: 0,
            Disjoint: true.into(),
        },
        |d| d.Frequency != 0,
    );
    let a = leer_consulta(gpu, &t0, 0u64, |v| *v != 0);
    let b = leer_consulta(gpu, &t1, 0u64, |v| *v != 0);
    let dur = (!d.Disjoint.as_bool() && b >= a)
        .then(|| Duration::from_secs_f64((b - a) as f64 / d.Frequency as f64));
    (r, dur)
}

fn mediana(mut v: Vec<Duration>) -> Duration {
    v.sort();
    v[v.len() / 2]
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// Canal verde de la fila `y` de una imagen BGRA.
fn fila_verde(pix: &[u8], ancho: u32, y: u32) -> Vec<f32> {
    (0..ancho)
        .map(|x| pix[((y * ancho + x) * 4 + 1) as usize] as f32)
        .collect()
}

/// Ancho de subida 10 %–90 % de un borde ascendente (en píxeles, con interpolación lineal).
fn ancho_subida(fila: &[f32], bajo: f32, alto: f32) -> f32 {
    let cruce = |umbral: f32| -> f32 {
        for x in 1..fila.len() {
            if fila[x - 1] < umbral && fila[x] >= umbral {
                return (x - 1) as f32 + (umbral - fila[x - 1]) / (fila[x] - fila[x - 1]);
            }
        }
        f32::NAN
    };
    let d = alto - bajo;
    cruce(bajo + 0.9 * d) - cruce(bajo + 0.1 * d)
}

fn pendiente_maxima(fila: &[f32]) -> f32 {
    fila.windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max)
}

/// Bilineal 1D estilo D3D (centros de píxel en +0.5), con borde recortado.
fn bilineal_1d(fila: &[f32], salida: usize) -> Vec<f32> {
    let escala = fila.len() as f32 / salida as f32;
    (0..salida)
        .map(|x| {
            let s = ((x as f32 + 0.5) * escala - 0.5).clamp(0.0, (fila.len() - 1) as f32);
            let i = s.floor() as usize;
            let j = (i + 1).min(fila.len() - 1);
            let t = s - i as f32;
            fila[i] * (1.0 - t) + fila[j] * t
        })
        .collect()
}

#[test]
fn cargar_en_warp_falla_limpio() {
    let gpu = crear_dispositivo(None, "WARP".into());
    // SAFETY: dispositivo vivo; solo este hilo lo usa.
    let r = unsafe { Amf::cargar(gpu.dispositivo.as_raw()) };
    match r {
        Err(Error::NoEsAmd { fabricante }) => assert_eq!(fabricante, 0x1414),
        otro => panic!("se esperaba NoEsAmd, salió {otro:?}"),
    }
}

#[test]
#[ignore = "necesita una GPU que no sea AMD (p. ej. la iGPU Intel)"]
fn cargar_en_gpu_no_amd_falla_limpio() {
    let Some(gpu) = gpu_donde(|v| v != AMD) else {
        eprintln!("no hay adaptador de hardware que no sea AMD; nada que probar");
        return;
    };
    // SAFETY: dispositivo vivo; solo este hilo lo usa.
    let r = unsafe { Amf::cargar(gpu.dispositivo.as_raw()) };
    eprintln!("{}: {:?}", gpu.nombre, r.as_ref().map(|_| ()));
    assert!(matches!(r, Err(Error::NoEsAmd { .. })), "{r:?}");
}

#[test]
#[ignore = "necesita una GPU AMD con driver"]
fn videosr_960x540_a_1080p() {
    let gpu = gpu_amd();
    // SAFETY: dispositivo vivo; solo este hilo usa su contexto inmediato.
    let amf = unsafe { Amf::cargar(gpu.dispositivo.as_raw()) }.expect("Amf::cargar");
    eprintln!("GPU: {} · runtime AMF {:?}", gpu.nombre, amf.version());

    // Borde vertical suave (rampa de 4 px de 40 a 215) en x = 478..482.
    let (wi, hi) = (960u32, 540u32);
    let (bajo, alto) = (40.0f32, 215.0f32);
    let perfil: Vec<f32> = (0..wi)
        .map(|x| {
            let t = ((x as f32 - 478.0) / 4.0).clamp(0.0, 1.0);
            bajo + (alto - bajo) * t
        })
        .collect();
    let mut pix = vec![0u8; (wi * hi * 4) as usize];
    for y in 0..hi {
        for x in 0..wi {
            let v = perfil[x as usize].round() as u8;
            let i = ((y * wi + x) * 4) as usize;
            pix[i..i + 4].copy_from_slice(&[v, v, v, 255]);
        }
    }
    let entrada = textura_bgra(&gpu, wi, hi, &pix);

    let mut sr =
        VideoSr::nuevo(&amf, Formato::Bgra, (wi, hi), (1920, 1080), 0.5).expect("VideoSr::nuevo");
    eprintln!("algoritmo activo: {:?}", sr.algoritmo());

    // SAFETY: textura viva del mismo dispositivo; contexto inmediato solo en este hilo.
    let salida = unsafe { sr.procesar(entrada.as_raw()) }.expect("procesar");
    assert_eq!(salida.tamano(), (1920, 1080));
    let (desc, out) = leer(&gpu, salida.as_raw());
    eprintln!(
        "salida: {}×{} formato {} capas {} enlaces 0x{:X} misc 0x{:X}",
        desc.Width, desc.Height, desc.Format.0, desc.ArraySize, desc.BindFlags, desc.MiscFlags
    );
    assert_eq!((desc.Width, desc.Height), (1920, 1080));
    assert_eq!(desc.Format, DXGI_FORMAT_B8G8R8A8_UNORM);

    let fila_sr = fila_verde(&out, 1920, 540);
    let fila_bl = bilineal_1d(&perfil, 1920);
    let (oscuro, claro) = (fila_sr[300], fila_sr[1600]);
    eprintln!("zonas planas: {oscuro} (esperado {bajo}), {claro} (esperado {alto})");
    assert!((oscuro - bajo).abs() <= 4.0 && (claro - alto).abs() <= 4.0);

    let subida_sr = ancho_subida(&fila_sr, bajo, alto);
    let subida_bl = ancho_subida(&fila_bl, bajo, alto);
    let pend_sr = pendiente_maxima(&fila_sr[900..1020]);
    let pend_bl = pendiente_maxima(&fila_bl[900..1020]);
    eprintln!(
        "borde 10–90 %: VideoSR {subida_sr:.2} px vs bilineal {subida_bl:.2} px · pendiente máx \
         {pend_sr:.1} vs {pend_bl:.1}"
    );
    eprintln!("fila VideoSR x=948..972: {:?}", &fila_sr[948..972]);
    assert!(
        subida_sr < subida_bl,
        "VideoSR no quedó más nítido que bilineal"
    );
    assert!(pend_sr > pend_bl);
    drop(salida);

    // Tiempos: llamada (CPU) y hasta que la GPU termina.
    let q = consulta_evento(&gpu);
    let mut cpu = Vec::new();
    let mut total = Vec::new();
    for _ in 0..33 {
        let t0 = Instant::now();
        // SAFETY: como arriba.
        let s: Textura = unsafe { sr.procesar(entrada.as_raw()) }.expect("procesar");
        let t1 = Instant::now();
        esperar_gpu(&gpu, &q);
        let t2 = Instant::now();
        cpu.push(t1 - t0);
        total.push(t2 - t0);
        drop(s);
    }
    // Las 3 primeras calientan cachés y compilación de shaders.
    let cpu = mediana(cpu[3..].to_vec());
    let total = mediana(total[3..].to_vec());
    // Tiempo de GPU puro, con marcas de tiempo alrededor de la llamada.
    let gpu_puro: Vec<Duration> = (0..30)
        .filter_map(|_| {
            // SAFETY: como arriba.
            tiempo_gpu(&gpu, || {
                unsafe { sr.procesar(entrada.as_raw()) }.expect("procesar")
            })
            .1
        })
        .collect();
    eprintln!(
        "VideoSR 960×540→1920×1080: mediana {:.3} ms por llamada (CPU), {:.3} ms de GPU, {:.3} ms \
         hasta fin de GPU (con Flush y espera)",
        ms(cpu),
        ms(mediana(gpu_puro)),
        ms(total)
    );
}

/// Cuadro 1920×1080 con un cuadrado de 100×100 en (x0, 490). Liso: blanco sobre negro.
/// Texturado: el cuadrado lleva un patrón pseudoaleatorio que se mueve con él, sobre un fondo con
/// ruido tenue fijo (más parecido a un juego que un cuadrado plano).
fn cuadro(x0: i32, texturado: bool) -> Vec<u8> {
    let (w, h) = (1920i32, 1080i32);
    let ruido = |a: i32, b: i32| -> u8 {
        let mut s = (a as u32).wrapping_mul(73_856_093) ^ (b as u32).wrapping_mul(19_349_663);
        s ^= s >> 13;
        s = s.wrapping_mul(0x5bd1_e995);
        s ^= s >> 15;
        (s & 0xff) as u8
    };
    let mut pix = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let dentro = (x0..x0 + 100).contains(&x) && (490..590).contains(&y);
            let v = match (dentro, texturado) {
                (true, false) => 255,
                (true, true) => 128 + ruido((x - x0) / 4, (y - 490) / 4) / 2,
                (false, false) => 0,
                (false, true) => ruido(x / 8, y / 8) / 4,
            };
            let i = ((y * w + x) * 4) as usize;
            pix[i..i + 4].copy_from_slice(&[v, v, v, 255]);
        }
    }
    pix
}

/// PSNR (dB) del canal verde entre dos imágenes BGRA.
fn psnr(a: &[u8], b: &[u8]) -> f64 {
    let n = (a.len() / 4) as f64;
    let mse: f64 = a
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_chunks::<4>().0)
        .map(|(p, q)| {
            let d = p[1] as f64 - q[1] as f64;
            d * d
        })
        .sum::<f64>()
        / n;
    10.0 * (255.0f64 * 255.0 / mse.max(1e-9)).log10()
}

/// Mezcla 50/50 (lo que daría un "interpolador" que solo funde los dos cuadros).
fn mezcla(a: &[u8], b: &[u8]) -> Vec<u8> {
    a.iter()
        .zip(b)
        .map(|(x, y)| (*x as u16 + *y as u16).div_ceil(2) as u8)
        .collect()
}

/// (centroide x, centroide y, brillo máximo) de una imagen BGRA.
fn medir_cuadrado(pix: &[u8], ancho: u32) -> (f64, f64, u8) {
    let (mut sx, mut sy, mut s, mut max) = (0.0f64, 0.0f64, 0.0f64, 0u8);
    for (i, p) in pix.as_chunks::<4>().0.iter().enumerate() {
        let v = p[1];
        max = max.max(v);
        if v > 20 {
            let (x, y) = ((i as u32 % ancho) as f64, (i as u32 / ancho) as f64);
            sx += x * v as f64;
            sy += y * v as f64;
            s += v as f64;
        }
    }
    (sx / s.max(1.0), sy / s.max(1.0), max)
}

/// `enviar` + `intermedio`.
fn paso(frc: &mut Frc, tex: &ID3D11Texture2D) -> Option<Textura> {
    // SAFETY: textura viva del mismo dispositivo; el contexto inmediato solo se usa en este hilo.
    unsafe { frc.enviar(tex.as_raw()) }.expect("enviar");
    frc.intermedio().expect("intermedio")
}

/// El caso pedido: cuadrado blanco en x=400 (A) y en x=600 (B) sobre negro.
#[test]
#[ignore = "necesita una GPU AMD con driver"]
fn frc_1080p_cuadrado_400_a_600() {
    let gpu = gpu_amd();
    // SAFETY: dispositivo vivo; solo este hilo usa su contexto inmediato.
    let amf = unsafe { Amf::cargar(gpu.dispositivo.as_raw()) }.expect("Amf::cargar");
    eprintln!("GPU: {} · runtime AMF {:?}", gpu.nombre, amf.version());

    let (pa, pb) = (cuadro(400, false), cuadro(600, false));
    let a = textura_bgra(&gpu, 1920, 1080, &pa);
    let b = textura_bgra(&gpu, 1920, 1080, &pb);
    let t0 = Instant::now();
    let mut frc = Frc::nuevo(&amf, Formato::Bgra, (1920, 1080)).expect("Frc::nuevo");
    eprintln!("Frc::nuevo: {:.1} ms", ms(t0.elapsed()));

    // Tras crear, los dos primeros envíos no dan intermedio (AMF aún no tiene movimiento).
    assert!(
        paso(&mut frc, &a).is_none(),
        "intermedio con un solo cuadro"
    );
    assert!(
        paso(&mut frc, &a).is_none(),
        "intermedio en el calentamiento"
    );
    let medio = paso(&mut frc, &b).expect("FRC no devolvió el intermedio entre A y B");
    assert_eq!(medio.tamano(), (1920, 1080));
    let (desc, pix) = leer(&gpu, medio.as_raw());
    eprintln!(
        "salida FRC: formato {} capas {} enlaces 0x{:X} misc 0x{:X}",
        desc.Format.0, desc.ArraySize, desc.BindFlags, desc.MiscFlags
    );
    let (cx, cy, max) = medir_cuadrado(&pix, desc.Width);
    let izquierda = cx - 49.5;
    let ideal = cuadro(500, false);
    eprintln!(
        "intermedio A→B: centroide ({cx:.1}, {cy:.1}) → x ≈ {izquierda:.1} (A=400, B=600) · brillo \
         máx {max} · PSNR vs ideal {:.1} dB, vs mezcla 50/50 {:.1} dB",
        psnr(&pix, &ideal),
        psnr(&pix, &mezcla(&pa, &pb))
    );
    assert!(
        (450.0..=550.0).contains(&izquierda),
        "el cuadrado no quedó entre A y B"
    );
    assert!((cy - 539.5).abs() < 20.0);
}

/// Movimiento moderado (60 px por cuadro, cuadrado texturado): debe ser interpolación real (más
/// cerca del cuadro ideal que de la mezcla), con tiempos y con `reiniciar`.
#[test]
#[ignore = "necesita una GPU AMD con driver"]
fn frc_1080p_movimiento_moderado() {
    let gpu = gpu_amd();
    // SAFETY: dispositivo vivo; solo este hilo usa su contexto inmediato.
    let amf = unsafe { Amf::cargar(gpu.dispositivo.as_raw()) }.expect("Amf::cargar");

    // Posiciones 300, 360, ..., 1500 y vuelta (onda triangular).
    let xs: Vec<i32> = (0..=20).map(|k| 300 + 60 * k).collect();
    let cuadros: Vec<Vec<u8>> = xs.iter().map(|&x| cuadro(x, true)).collect();
    let texs: Vec<ID3D11Texture2D> = cuadros
        .iter()
        .map(|c| textura_bgra(&gpu, 1920, 1080, c))
        .collect();
    let orden: Vec<usize> = (0..=20).chain((0..20).rev()).collect();

    let mut frc = Frc::nuevo(&amf, Formato::Bgra, (1920, 1080)).expect("Frc::nuevo");
    let q = consulta_evento(&gpu);
    let (mut cpu, mut total) = (Vec::new(), Vec::new());
    let mut peor_margen = f64::INFINITY;
    for (n, par) in orden.windows(2).enumerate() {
        let (i0, i1) = (par[0], par[1]);
        if n == 0 {
            assert!(paso(&mut frc, &texs[i0]).is_none());
        }
        let t0 = Instant::now();
        let salida = paso(&mut frc, &texs[i1]);
        let t1 = Instant::now();
        esperar_gpu(&gpu, &q);
        let t2 = Instant::now();
        if n == 0 {
            assert!(salida.is_none(), "intermedio en el calentamiento");
            continue;
        }
        let salida = salida.expect("sin intermedio tras el calentamiento");
        cpu.push(t1 - t0);
        total.push(t2 - t0);
        if n <= 6 {
            let (_, pix) = leer(&gpu, salida.as_raw());
            let ideal = cuadro((xs[i0] + xs[i1]) / 2, true);
            let (p_ideal, p_mezcla) = (
                psnr(&pix, &ideal),
                psnr(&pix, &mezcla(&cuadros[i0], &cuadros[i1])),
            );
            eprintln!(
                "{} → {}: PSNR vs ideal {p_ideal:.1} dB, vs mezcla {p_mezcla:.1} dB",
                xs[i0], xs[i1]
            );
            peor_margen = peor_margen.min(p_ideal - p_mezcla);
        }
    }
    assert!(
        peor_margen > 5.0,
        "FRC no interpoló (margen sobre la mezcla {peor_margen:.1} dB)"
    );
    // Tiempo de GPU puro: sigue la onda triangular otra vuelta.
    let gpu_puro: Vec<Duration> = orden
        .iter()
        .filter_map(|&i| {
            let (s, d) = tiempo_gpu(&gpu, || paso(&mut frc, &texs[i]));
            s.and(d)
        })
        .collect();
    eprintln!(
        "FRC 1920×1080: mediana {:.3} ms por intermedio (CPU, enviar+intermedio), {:.3} ms de GPU, \
         {:.3} ms hasta fin de GPU con Flush y espera ({} y {} muestras)",
        ms(mediana(cpu.clone())),
        ms(mediana(gpu_puro.clone())),
        ms(mediana(total.clone())),
        cpu.len(),
        gpu_puro.len()
    );

    // Corte: tras reiniciar, el primer cuadro no da intermedio y el segundo ya interpola.
    frc.reiniciar();
    assert!(
        paso(&mut frc, &texs[10]).is_none(),
        "intermedio a través del corte"
    );
    let tras = paso(&mut frc, &texs[11]).expect("sin intermedio tras reiniciar");
    let (_, pix) = leer(&gpu, tras.as_raw());
    let ideal = cuadro((xs[10] + xs[11]) / 2, true);
    let (p_ideal, p_mezcla) = (
        psnr(&pix, &ideal),
        psnr(&pix, &mezcla(&cuadros[10], &cuadros[11])),
    );
    eprintln!("tras reiniciar: PSNR vs ideal {p_ideal:.1} dB, vs mezcla {p_mezcla:.1} dB");
    assert!(p_ideal > p_mezcla + 5.0);
}

/// Luma 1920×1080 (rango TV) con un cuadrado blanco de 100×100 en (x0, 490) sobre negro.
fn luma_cuadro(x0: u32) -> Vec<u8> {
    let (w, h) = (1920u32, 1080u32);
    (0..h)
        .flat_map(|y| {
            (0..w).map(move |x| {
                if (x0..x0 + 100).contains(&x) && (490..590).contains(&y) {
                    235
                } else {
                    16
                }
            })
        })
        .collect()
}

/// Textura NV12 con esa luma y croma neutra (como las del sink de Remote Play).
fn textura_nv12(gpu: &Gpu, ancho: u32, alto: u32, luma: &[u8]) -> ID3D11Texture2D {
    assert_eq!(luma.len(), (ancho * alto) as usize);
    // NV12 inicial: el plano UV va justo después de la luma, con el mismo paso.
    let mut datos = luma.to_vec();
    datos.resize((ancho * alto * 3 / 2) as usize, 128);
    let desc = D3D11_TEXTURE2D_DESC {
        Width: ancho,
        Height: alto,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_NV12,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let sub = D3D11_SUBRESOURCE_DATA {
        pSysMem: datos.as_ptr().cast(),
        SysMemPitch: ancho,
        SysMemSlicePitch: 0,
    };
    let mut t = None;
    // SAFETY: descripción y datos válidos.
    unsafe {
        gpu.dispositivo
            .CreateTexture2D(&desc, Some(&sub), Some(&mut t))
            .expect("CreateTexture2D NV12");
    }
    t.unwrap()
}

/// Luma (`ancho`×`alto`, arriba a la izquierda) de una textura NV12 y su descripción.
fn leer_luma(
    gpu: &Gpu,
    raw: *mut core::ffi::c_void,
    ancho: u32,
    alto: u32,
) -> (D3D11_TEXTURE2D_DESC, Vec<u8>) {
    // SAFETY: `raw` es un ID3D11Texture2D vivo de este dispositivo.
    unsafe {
        let tex = ID3D11Texture2D::from_raw_borrowed(&raw).expect("textura nula");
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        tex.GetDesc(&mut desc);
        let mut copia_desc = desc;
        copia_desc.Usage = D3D11_USAGE_STAGING;
        copia_desc.BindFlags = 0;
        copia_desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        copia_desc.MiscFlags = 0;
        copia_desc.MipLevels = 1;
        copia_desc.ArraySize = 1;
        let mut copia = None;
        gpu.dispositivo
            .CreateTexture2D(&copia_desc, None, Some(&mut copia))
            .expect("staging NV12");
        let copia = copia.unwrap();
        gpu.contexto
            .CopySubresourceRegion(&copia, 0, 0, 0, 0, tex, 0, None);
        let mut mapa = D3D11_MAPPED_SUBRESOURCE::default();
        gpu.contexto
            .Map(&copia, 0, D3D11_MAP_READ, 0, Some(&mut mapa))
            .expect("Map");
        let (w, h) = (
            ancho.min(desc.Width) as usize,
            alto.min(desc.Height) as usize,
        );
        let mut out = vec![0u8; w * h];
        for y in 0..h {
            let origen = (mapa.pData as *const u8).add(y * mapa.RowPitch as usize);
            std::ptr::copy_nonoverlapping(origen, out.as_mut_ptr().add(y * w), w);
        }
        gpu.contexto.Unmap(&copia, 0);
        (desc, out)
    }
}

/// Centroide x de lo claro de una luma.
fn centroide_x(luma: &[u8], ancho: usize) -> f64 {
    let (mut sx, mut s) = (0.0f64, 0.0f64);
    for (i, &v) in luma.iter().enumerate() {
        if v > 60 {
            sx += (i % ancho) as f64 * v as f64;
            s += v as f64;
        }
    }
    sx / s.max(1.0)
}

/// FRC directo sobre NV12, el formato en que llega el video de Remote Play (D3D11VA): el
/// intermedio entre el cuadrado en x=400 y en x=600 debe quedar en medio, y en NV12. Los
/// cuadros van en texturas distintas por turnos, como en el sink.
#[test]
#[ignore = "necesita una GPU AMD con driver"]
fn frc_nv12_1080p() {
    let gpu = gpu_amd();
    // SAFETY: dispositivo vivo; solo este hilo usa su contexto inmediato.
    let amf = unsafe { Amf::cargar(gpu.dispositivo.as_raw()) }.expect("Amf::cargar");
    eprintln!("GPU: {} · runtime AMF {:?}", gpu.nombre, amf.version());
    let xs = [400u32, 400, 600, 800, 1000];
    let texs: Vec<ID3D11Texture2D> = xs
        .iter()
        .map(|&x| textura_nv12(&gpu, 1920, 1080, &luma_cuadro(x)))
        .collect();
    let t0 = Instant::now();
    let mut frc = Frc::nuevo(&amf, Formato::Nv12, (1920, 1080)).expect("Frc::nuevo NV12");
    eprintln!("Frc::nuevo NV12: {:.1} ms", ms(t0.elapsed()));
    assert!(
        paso(&mut frc, &texs[0]).is_none(),
        "intermedio con un solo cuadro"
    );
    assert!(
        paso(&mut frc, &texs[1]).is_none(),
        "intermedio en el calentamiento"
    );
    let mut tiempos = Vec::new();
    for i in 2..xs.len() {
        let t = Instant::now();
        let medio = paso(&mut frc, &texs[i]).expect("FRC no devolvió el intermedio");
        tiempos.push(t.elapsed());
        let (desc, luma) = leer_luma(&gpu, medio.as_raw(), 1920, 1080);
        assert_eq!(desc.Format, DXGI_FORMAT_NV12, "la salida no es NV12");
        let izquierda = centroide_x(&luma, 1920) - 49.5;
        let ideal = (xs[i - 1] + xs[i]) as f64 / 2.0;
        eprintln!(
            "{} → {}: cuadrado en x ≈ {izquierda:.1} (ideal {ideal}) · salida {}×{}",
            xs[i - 1],
            xs[i],
            desc.Width,
            desc.Height
        );
        assert!(
            (izquierda - ideal).abs() <= 50.0,
            "el cuadrado no quedó entre los dos cuadros"
        );
    }
    eprintln!(
        "enviar+intermedio (CPU): {:.2} ms de mediana",
        ms(mediana(tiempos))
    );
}
