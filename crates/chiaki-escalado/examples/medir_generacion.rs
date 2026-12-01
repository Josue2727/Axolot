// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: medida nueva de Axolot.
//! Compara **sin ventana** (no abre ni presenta nada en pantalla) la intermedia de AMD FSR Frame
//! Generation 4 (con el flujo óptico propio) con la de la fluidez AMD (AMF FRC) sobre un video
//! sintético de 1080p60: PSNR contra la referencia real del instante intermedio (renderizada),
//! tiempo de GPU, tiempo hasta tener la intermedia y memoria.
//!
//! FSR FG 4 no viene en el driver: hay que pasar la DLL firmada del SDK (`--dll RUTA` al
//! `amd_fidelityfx_loader_dx12.dll`, con `amd_fidelityfx_framegeneration_dx12.dll` al lado).
//!
//! `cargo run --release -p chiaki-escalado --example medir_generacion -- --dll RUTA`

#[cfg(windows)]
fn main() {
    medir::main();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("solo Windows");
}

#[cfg(windows)]
mod medir {
    use std::path::PathBuf;
    use std::time::Instant;

    use chiaki_amf::{Amf, Formato, Frc};
    use chiaki_escalado::ffx::Biblioteca;
    use chiaki_escalado::{Interpolador, prueba};
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::Dxgi::Common::{
        DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC,
    };
    use windows::Win32::Graphics::Dxgi::{
        DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO, IDXGIAdapter3, IDXGIDevice,
    };
    use windows::core::Interface;

    const TAM: (u32, u32) = (1920, 1080);
    const CUADROS: usize = 150;
    const CORTE_CADA: usize = 50;
    /// Cuadros que no se miden tras crear o tras un corte.
    const CALENTAR: usize = 4;
    /// Borde que no se mide (la escena entra y sale por ahí).
    const BORDE: u32 = 64;

    /// Movimiento por cuadro real (60 fps), en píxeles: el del fondo y, si hay, el de un objeto
    /// de 360×240 delante (que tapa y destapa el fondo).
    type Mov = ((f32, f32), Option<(f32, f32)>);
    const CASOS: [(&str, Mov); 5] = [
        ("quieto", ((0.0, 0.0), None)),
        ("paneo lento (4, −1,5 px)", ((4.0, -1.5), None)),
        ("paneo (12, −4 px)", ((12.0, -4.0), None)),
        ("paneo rápido (32, −10 px)", ((32.0, -10.0), None)),
        ("objeto (−14, 7 px) sobre paneo (6, −2 px)", ((6.0, -2.0), Some((-14.0, 7.0)))),
    ];

    fn posicion(t: f32, v: (f32, f32)) -> (f32, f32) {
        let escena = (t / CORTE_CADA as f32).floor() * 5000.0;
        (escena + v.0 * t, v.1 * t)
    }

    /// Cuadro en el instante `t` (en cuadros reales; 2,5 = la intermedia entre 2 y 3). Las
    /// escenas impares van más oscuras, para que el corte sea evidente.
    fn cuadro(t: f32, m: Mov) -> Vec<u8> {
        let escena = (t / CORTE_CADA as f32).floor() as usize;
        let (dx, dy) = posicion(t, m.0);
        let mut c = prueba::patron(TAM.0, TAM.1, dx, dy, 1);
        if let Some(o) = m.1 {
            // Objeto: tablero fino con degradado, que vuelve a empezar en cada escena.
            let local = t - (t / CORTE_CADA as f32).floor() * CORTE_CADA as f32;
            let (ox, oy) = (1100.0 + o.0 * local, 380.0 + o.1 * local);
            for y in 0..240u32 {
                for x in 0..360u32 {
                    // Muestreo con antialias sencillo (4 submuestras) para el desplazamiento
                    // subpíxel.
                    let mut l = 0.0;
                    for (sx, sy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                        let (u, v) = (x as f32 + sx, y as f32 + sy);
                        let tablero = ((u / 12.0).floor() + (v / 12.0).floor()) as i32 % 2 == 0;
                        l += if tablero { 0.85 - u / 900.0 } else { 0.15 + v / 900.0 };
                    }
                    let l = l / 4.0;
                    let (px, py) = (ox.round() as i32 + x as i32, oy.round() as i32 + y as i32);
                    if px < 0 || py < 0 || px >= TAM.0 as i32 || py >= TAM.1 as i32 {
                        continue;
                    }
                    let i = ((py as u32 * TAM.0 + px as u32) * 4) as usize;
                    c[i] = (l * 120.0) as u8;
                    c[i + 1] = (l * 255.0) as u8;
                    c[i + 2] = (l * 90.0 + 40.0) as u8;
                }
            }
        }
        if escena % 2 == 1 {
            for p in c.as_chunks_mut::<4>().0 {
                for x in &mut p[..3] {
                    *x /= 2;
                }
            }
        }
        c
    }

    /// PSNR (dB) en RGB dentro de `zona` (x0, y0, x1, y1).
    fn psnr(a: &[u8], b: &[u8], zona: (u32, u32, u32, u32)) -> f64 {
        let (x0, y0, x1, y1) = zona;
        let (mut s, mut n) = (0f64, 0u64);
        for y in y0..y1 {
            for x in x0..x1 {
                let i = ((y * TAM.0 + x) * 4) as usize;
                for c in 0..3 {
                    let d = f64::from(a[i + c]) - f64::from(b[i + c]);
                    s += d * d;
                    n += 1;
                }
            }
        }
        let mse = s / n.max(1) as f64;
        if mse <= 1e-10 {
            99.0
        } else {
            10.0 * (255.0 * 255.0 / mse).log10()
        }
    }

    /// Imagen (sin borde ni HUD) y HUD.
    fn zonas() -> [(u32, u32, u32, u32); 2] {
        let (w, h) = TAM;
        [
            (BORDE, h / 10 + 8, w - BORDE, h - BORDE),
            (4, 4, w / 6 - 4, h / 10 - 4),
        ]
    }

    fn mezcla(a: &[u8], b: &[u8]) -> Vec<u8> {
        a.iter()
            .zip(b)
            .map(|(&x, &y)| u8::try_from((u16::from(x) + u16::from(y)).div_ceil(2)).unwrap_or(255))
            .collect()
    }

    fn memoria_local(d: &ID3D11Device) -> u64 {
        // SAFETY: consultas de solo lectura sobre el adaptador del dispositivo.
        unsafe {
            d.cast::<IDXGIDevice>()
                .and_then(|d| d.GetAdapter())
                .and_then(|a| a.cast::<IDXGIAdapter3>())
                .and_then(|a| {
                    let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
                    a.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info)
                        .map(|_| info.CurrentUsage)
                })
                .unwrap_or(0)
        }
    }

    fn percentil(v: &mut [f64], p: usize) -> f64 {
        if v.is_empty() {
            return f64::NAN;
        }
        v.sort_by(|a, b| a.total_cmp(b));
        v[(v.len() * p / 100).min(v.len() - 1)]
    }

    fn mb(b: u64) -> f64 {
        b as f64 / (1024.0 * 1024.0)
    }

    fn media(v: &[f64]) -> f64 {
        v.iter().sum::<f64>() / v.len().max(1) as f64
    }

    /// ¿Se mide la intermedia entre el cuadro `k - 1` y `k`?
    fn cuenta(k: usize) -> bool {
        k % CORTE_CADA >= CALENTAR
    }

    #[derive(Default)]
    struct Resultado {
        imagen: Vec<f64>,
        hud: Vec<f64>,
        gpu: Vec<f64>,
        /// Solo el flujo óptico (FSR FG).
        flujo: Vec<f64>,
        hasta: Vec<f64>,
        crear_ms: f64,
        mem_efecto: u64,
        mem_proceso: u64,
        nota: String,
    }

    fn fsr_fg(lib: &'static Biblioteca, v: Mov, nombre: &str, cuadros: &[Vec<u8>]) -> Result<Resultado, String> {
        let d11 = prueba::d3d11().map_err(|e| e.to_string())?;
        let mut it = Interpolador::nuevo(&d11, lib)?;
        let antes = memoria_local(&d11);
        let t = Instant::now();
        // BGRA, como las imágenes RGB del visor (`Gpu::a_rgb`).
        it.preparar(TAM, DXGI_FORMAT_B8G8R8A8_UNORM)?;
        let mut r = Resultado {
            crear_ms: t.elapsed().as_secs_f64() * 1000.0,
            ..Default::default()
        };
        it.medir()?;
        let (d, c) = (it.dispositivo11().clone(), it.contexto11().clone());
        let tex = it.textura_entrada().ok_or("no input")?.clone();
        for (k, f) in cuadros.iter().enumerate() {
            prueba::subir_a(&c, &tex, &bgra(f), TAM.0);
            let t = Instant::now();
            it.procesar(k % CORTE_CADA == 0, 1000.0 / 60.0)?;
            let ti = it.tiempos()?;
            let hasta = t.elapsed().as_secs_f64() * 1000.0;
            if !cuenta(k) {
                continue;
            }
            r.gpu.push(ti.flujo + ti.generar);
            r.flujo.push(ti.flujo);
            r.hasta.push(hasta);
            let (s, _, _) = prueba::leer(&d, &c, it.textura_salida().ok_or("no output")?, 4)
                .map_err(|e| e.to_string())?;
            let s = bgra(&s);
            let referencia = cuadro(k as f32 - 0.5, v);
            let [zi, zh] = zonas();
            r.imagen.push(psnr(&s, &referencia, zi));
            r.hud.push(psnr(&s, &referencia, zh));
            if k == CORTE_CADA - 1 {
                guardar(&format!("fg_{nombre}"), &s);
            }
        }
        r.mem_proceso = memoria_local(&d11).saturating_sub(antes);
        if let Some((fg, flujo, compartidas)) = it.memoria() {
            r.mem_efecto = fg;
            r.nota = format!(
                "FSR FG {} · flujo {:.2} ms (mediana), {:.0} MB · compartidas {:.0} MB",
                it.version().unwrap_or("?"),
                percentil(&mut r.flujo, 50),
                mb(flujo),
                mb(compartidas)
            );
        }
        Ok(r)
    }

    /// RGBA ↔ BGRA.
    fn bgra(rgba: &[u8]) -> Vec<u8> {
        let mut v = rgba.to_vec();
        for p in v.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
        }
        v
    }

    fn textura(d: &ID3D11Device, rgba: &[u8]) -> Result<ID3D11Texture2D, String> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: TAM.0,
            Height: TAM.1,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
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
            pSysMem: rgba.as_ptr().cast(),
            SysMemPitch: TAM.0 * 4,
            SysMemSlicePitch: 0,
        };
        let mut t = None;
        // SAFETY: descripción y datos válidos.
        unsafe { d.CreateTexture2D(&desc, Some(&datos), Some(&mut t)) }.map_err(|e| e.to_string())?;
        t.ok_or_else(|| "null texture".into())
    }

    fn amf_frc(v: Mov, nombre: &str, cuadros: &[Vec<u8>]) -> Result<Resultado, String> {
        let d11 = prueba::d3d11().map_err(|e| e.to_string())?;
        // SAFETY: dispositivo vivo; solo este hilo usa su contexto inmediato.
        let amf = unsafe { Amf::cargar(d11.as_raw()) }.map_err(|e| e.to_string())?;
        let c = {
            // SAFETY: dispositivo vivo.
            unsafe { d11.GetImmediateContext() }.map_err(|e| e.to_string())?
        };
        let antes = memoria_local(&d11);
        let t = Instant::now();
        let mut frc = Frc::nuevo(&amf, Formato::Rgba, TAM).map_err(|e| e.to_string())?;
        let mut r = Resultado {
            crear_ms: t.elapsed().as_secs_f64() * 1000.0,
            nota: format!("AMF {:?}", amf.version()),
            ..Default::default()
        };
        let m = chiaki_escalado::marcas::Marcas11::nueva(&d11)?;
        // Tres texturas que se turnan (como `Gpu::a_rgb` del visor).
        let texturas = (0..3)
            .map(|_| textura(&d11, &cuadros[0]))
            .collect::<Result<Vec<_>, _>>()?;
        for (k, f) in cuadros.iter().enumerate() {
            let tex = &texturas[k % 3];
            prueba::subir_a(&c, tex, f, TAM.0);
            if k % CORTE_CADA == 0 && k > 0 {
                frc.reiniciar();
            }
            let t = Instant::now();
            m.empezar(&c);
            // SAFETY: textura viva del mismo dispositivo.
            unsafe { frc.enviar(tex.as_raw()) }.map_err(|e| e.to_string())?;
            let salida = frc.intermedio().map_err(|e| e.to_string())?;
            m.terminar(&c);
            // Espera a que la GPU pase la marca final: la intermedia ya está hecha.
            let gpu = m.ms(&c);
            let hasta = t.elapsed().as_secs_f64() * 1000.0;
            let Some(salida) = salida else {
                continue;
            };
            if !cuenta(k) {
                continue;
            }
            r.gpu.push(gpu);
            r.hasta.push(hasta);
            let raw = salida.as_raw();
            // SAFETY: la salida de FRC es un ID3D11Texture2D vivo de este dispositivo.
            let t2 = unsafe { ID3D11Texture2D::from_raw_borrowed(&raw) }.ok_or("null FRC output")?;
            let (s, _, _) = prueba::leer(&d11, &c, t2, 4).map_err(|e| e.to_string())?;
            let referencia = cuadro(k as f32 - 0.5, v);
            let [zi, zh] = zonas();
            r.imagen.push(psnr(&s, &referencia, zi));
            r.hud.push(psnr(&s, &referencia, zh));
            if k == CORTE_CADA - 1 {
                guardar(&format!("frc_{nombre}"), &s);
            }
        }
        r.mem_proceso = memoria_local(&d11).saturating_sub(antes);
        Ok(r)
    }

    /// Con `MEDIR_GENERACION_PNG=carpeta`, guarda un recorte 1:1 de la intermedia (para mirarla).
    fn guardar(nombre: &str, rgba: &[u8]) {
        let Some(dir) = std::env::var_os("MEDIR_GENERACION_PNG") else {
            return;
        };
        // PPM sin dependencias: recorte de 640×360 del centro.
        let (cw, ch) = (640u32, 360u32);
        let (x0, y0) = ((TAM.0 - cw) / 2, (TAM.1 - ch) / 2);
        let mut v = format!("P6\n{cw} {ch}\n255\n").into_bytes();
        for y in y0..y0 + ch {
            for x in x0..x0 + cw {
                let i = ((y * TAM.0 + x) * 4) as usize;
                v.extend_from_slice(&rgba[i..i + 3]);
            }
        }
        let _ = std::fs::write(PathBuf::from(dir).join(format!("{nombre}.ppm")), v);
    }

    fn linea(caso: &str, metodo: &str, r: &mut Resultado) {
        println!(
            "| {caso} | {metodo} | {:.2} (mín {:.2}) | {:.2} | {:.2} / {:.2} | {:.2} | {:.0} | {:.0} / {:.0} | {} |",
            media(&r.imagen),
            r.imagen.iter().copied().fold(f64::INFINITY, f64::min),
            media(&r.hud),
            percentil(&mut r.gpu, 50),
            percentil(&mut r.gpu, 95),
            percentil(&mut r.hasta, 50),
            r.crear_ms,
            mb(r.mem_efecto),
            mb(r.mem_proceso),
            r.nota
        );
    }

    pub fn main() {
        let mut args = std::env::args().skip(1);
        let mut dll = std::env::var_os("AXOLOT_FSR_FG_DLL").map(PathBuf::from);
        while let Some(a) = args.next() {
            if a == "--dll" {
                dll = args.next().map(PathBuf::from);
            }
        }
        let lib = dll.as_deref().map(Biblioteca::de_ruta);
        if let Some(Err(e)) = &lib {
            eprintln!("FSR FG: {e}");
        }
        println!(
            "| Escena | Método | PSNR imagen (dB) | PSNR HUD (dB) | GPU ms (mediana / p95) | ms hasta la intermedia (mediana) | crear (ms) | memoria efecto / proceso (MB) | nota |"
        );
        println!("|---|---|---|---|---|---|---|---|---|");
        for (n, (caso, v)) in CASOS.into_iter().enumerate() {
            let nombre = n.to_string();
            let cuadros: Vec<Vec<u8>> = (0..CUADROS).map(|k| cuadro(k as f32, v)).collect();
            // Referencias: repetir el cuadro anterior y mezclar 50/50.
            let (mut rep, mut mez, mut rep_hud) = (Vec::new(), Vec::new(), Vec::new());
            for k in (1..CUADROS).filter(|&k| cuenta(k)) {
                let referencia = cuadro(k as f32 - 0.5, v);
                let [zi, zh] = zonas();
                rep.push(psnr(&cuadros[k - 1], &referencia, zi));
                rep_hud.push(psnr(&cuadros[k - 1], &referencia, zh));
                mez.push(psnr(&mezcla(&cuadros[k - 1], &cuadros[k]), &referencia, zi));
            }
            println!(
                "| {caso} | repetir el anterior | {:.2} | {:.2} | — | — | — | — | |",
                media(&rep),
                media(&rep_hud)
            );
            println!("| {caso} | mezcla 50/50 | {:.2} | — | — | — | — | — | |", media(&mez));
            match amf_frc(v, &nombre, &cuadros) {
                Ok(mut r) => linea(caso, "AMF FRC (F6)", &mut r),
                Err(e) => println!("| {caso} | AMF FRC (F6) | error: {e} |"),
            }
            if let Some(Ok(lib)) = lib {
                match fsr_fg(lib, v, &nombre, &cuadros) {
                    Ok(mut r) => linea(caso, "FSR FG 4 + flujo propio", &mut r),
                    Err(e) => println!("| {caso} | FSR FG 4 | error: {e} |"),
                }
            }
        }
    }
}
