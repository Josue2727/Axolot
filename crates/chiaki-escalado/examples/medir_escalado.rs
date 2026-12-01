// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: medida nueva de Axolot.
//! Mide FSR con flujo óptico **sin ventana** (no abre nada en pantalla): pasa un video sintético
//! por el camino del visor y toma el tiempo de GPU de cada cuadro con marcas de tiempo (D3D11
//! para el flujo, D3D12 para FSR), la memoria y, con `--calidad`, el PSNR contra una referencia
//! renderizada a la resolución de salida. Extra: con `AXOLOT_XESS_DIR` (la carpeta con la
//! `libxess.dll` bajada por `sdk::XESS`), también Intel XeSS, con los dos signos de los vectores.
//!
//! `cargo run --release -p chiaki-escalado --example medir_escalado [-- --calidad]`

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
    use std::time::Instant;

    use chiaki_escalado::corte::{Detector, Huella};
    use chiaki_escalado::{Escalador, Preferencia, prueba, sdk, xess};
    use windows::Win32::Graphics::Dxgi::{
        DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO, IDXGIAdapter3, IDXGIDevice,
    };
    use windows::core::Interface;

    /// Movimiento de la escena por cuadro (píxeles de entrada) y cada cuántos cuadros hay un
    /// corte (salto a otra parte de la escena, más oscura o más clara).
    const PANEO: (f32, f32) = (3.5, -1.25);
    const CORTE_CADA: usize = 60;
    const CALENTAR: usize = 30;
    const MEDIR: usize = 240;

    fn posicion(i: usize) -> (f32, f32) {
        let escena = (i / CORTE_CADA) as f32 * 5000.0;
        (escena + PANEO.0 * i as f32, PANEO.1 * i as f32)
    }

    fn luma(rgba: &[u8]) -> Vec<u8> {
        rgba.as_chunks::<4>()
            .0
            .iter()
            .map(|p| ((u32::from(p[0]) * 54 + u32::from(p[1]) * 183 + u32::from(p[2]) * 19) >> 8) as u8)
            .collect()
    }

    fn memoria_local(e: &Escalador) -> u64 {
        // SAFETY: consultas de solo lectura sobre el adaptador del dispositivo.
        unsafe {
            e.dispositivo11()
                .cast::<IDXGIDevice>()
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
        v.sort_by(|a, b| a.total_cmp(b));
        v[(v.len() * p / 100).min(v.len() - 1)]
    }

    fn mb(b: u64) -> f64 {
        b as f64 / (1024.0 * 1024.0)
    }

    /// Qué escala: FSR con una preferencia, o XeSS con un signo de los vectores.
    #[derive(Clone, Copy)]
    enum Cual {
        Fsr(Preferencia),
        Xess(&'static xess::Biblioteca, f32),
    }

    impl Cual {
        fn nombre(&self) -> String {
            match self {
                Cual::Fsr(p) => format!("{p:?}"),
                Cual::Xess(_, s) => format!("XeSS (vectores {s:+})"),
            }
        }

        fn escalador(&self, d11: &windows::Win32::Graphics::Direct3D11::ID3D11Device) -> Result<Escalador, String> {
            match *self {
                Cual::Fsr(p) => Escalador::nuevo(d11, p),
                Cual::Xess(lib, s) => Escalador::nuevo_xess_con_signo(d11, lib, s),
            }
        }
    }

    /// FSR 4 y 3.1 y, con `AXOLOT_XESS_DIR`, XeSS con los dos signos.
    fn motores() -> Vec<Cual> {
        let mut v = vec![Cual::Fsr(Preferencia::Auto), Cual::Fsr(Preferencia::Fsr3)];
        if let Some(dir) = std::env::var_os("AXOLOT_XESS_DIR") {
            match sdk::XESS
                .verificar(std::path::Path::new(&dir))
                .map_err(|f| format!("{f:?}"))
                .and_then(|r| xess::Biblioteca::de_ruta(&r))
            {
                Ok(lib) => v.extend([Cual::Xess(lib, 1.0), Cual::Xess(lib, -1.0)]),
                Err(e) => eprintln!("XeSS: {e}"),
            }
        }
        v
    }

    /// Un video sintético: tamaño, cuadros RGBA y cuáles son cortes.
    type Video = ((u32, u32), Vec<Vec<u8>>, Vec<bool>);

    struct Fila {
        caso: String,
        version: String,
        crear_ms: f64,
        flujo: (f64, f64),
        fsr: (f64, f64),
        total: (f64, f64),
        mem_fsr: u64,
        mem_flujo: u64,
        mem_compartidas: u64,
        mem_proceso: u64,
    }

    fn medir(
        entrada: (u32, u32),
        salida: (u32, u32),
        cual: Cual,
        cuadros: &[Vec<u8>],
        cortes: &[bool],
    ) -> Result<Fila, String> {
        let d11 = prueba::d3d11().map_err(|e| e.to_string())?;
        let mut e = cual.escalador(&d11)?;
        let antes = memoria_local(&e);
        let t = Instant::now();
        e.preparar(entrada, salida)?;
        let crear_ms = t.elapsed().as_secs_f64() * 1000.0;
        e.medir()?;
        let (mut fl, mut fs, mut to) = (Vec::new(), Vec::new(), Vec::new());
        for (i, (f, &corte)) in cuadros.iter().zip(cortes).enumerate() {
            prueba::subir(&e, f, entrada.0);
            e.procesar(corte, 16.7)?;
            let ti = e.tiempos()?;
            if i >= CALENTAR {
                fl.push(ti.flujo);
                fs.push(ti.fsr);
                to.push(ti.flujo + ti.fsr);
            }
        }
        let despues = memoria_local(&e);
        let (mem_fsr, mem_flujo, mem_compartidas) = e.memoria().unwrap_or_default();
        let par = |v: &mut Vec<f64>| (percentil(v, 50), percentil(v, 95));
        Ok(Fila {
            caso: format!("{}×{} → {}×{}", entrada.0, entrada.1, salida.0, salida.1),
            version: e.version().unwrap_or("?").to_owned(),
            crear_ms,
            flujo: par(&mut fl),
            fsr: par(&mut fs),
            total: par(&mut to),
            mem_fsr,
            mem_flujo,
            mem_compartidas,
            mem_proceso: despues.saturating_sub(antes),
        })
    }

    /// PSNR de la luma (dB) entre dos imágenes RGBA de `w`×`h`, sin los 64 píxeles del borde (por
    /// donde entra escena nueva) ni el HUD (rayas de 3 píxeles que a media resolución se pierden:
    /// ningún escalador puede recuperarlas).
    fn psnr(a: &[u8], b: &[u8], w: usize, h: usize) -> f64 {
        let (la, lb) = (luma(a), luma(b));
        let (mut s, mut n) = (0.0, 0.0);
        for y in 64..h - 64 {
            for x in 64..w - 64 {
                if x < w / 6 + 8 && y < h / 10 + 8 {
                    continue;
                }
                let d = f64::from(la[y * w + x]) - f64::from(lb[y * w + x]);
                s += d * d;
                n += 1.0;
            }
        }
        10.0 * (255.0f64 * 255.0 / (s / n).max(1e-9)).log10()
    }

    /// Escalado bilineal en la CPU (lo que hace el visor sin FSR: `SampleLevel` lineal).
    fn bilineal(src: &[u8], (w, h): (u32, u32), (ow, oh): (u32, u32)) -> Vec<u8> {
        let mut v = Vec::with_capacity((ow * oh * 4) as usize);
        let px = |x: i64, y: i64, c: usize| {
            let x = x.clamp(0, i64::from(w) - 1) as usize;
            let y = y.clamp(0, i64::from(h) - 1) as usize;
            f32::from(src[(y * w as usize + x) * 4 + c])
        };
        for y in 0..oh {
            let fy = (y as f32 + 0.5) * h as f32 / oh as f32 - 0.5;
            let y0 = fy.floor();
            let ty = fy - y0;
            for x in 0..ow {
                let fx = (x as f32 + 0.5) * w as f32 / ow as f32 - 0.5;
                let x0 = fx.floor();
                let tx = fx - x0;
                for c in 0..4 {
                    let (x0, y0) = (x0 as i64, y0 as i64);
                    let a = px(x0, y0, c) * (1.0 - tx) + px(x0 + 1, y0, c) * tx;
                    let b = px(x0, y0 + 1, c) * (1.0 - tx) + px(x0 + 1, y0 + 1, c) * tx;
                    v.push((a * (1.0 - ty) + b * ty).round() as u8);
                }
            }
        }
        v
    }

    /// Calidad 1080p → 4K: la entrada es la escena a 4K promediada 2×2 (como un juego a 1080p);
    /// la referencia, la misma escena renderizada a 4K. Quieta y en paneo; PSNR medio de los
    /// últimos 5 de 30 cuadros (con la historia de FSR ya acumulada).
    fn calidad() -> Result<(), String> {
        let (ew, eh) = (1920u32, 1080u32);
        let (sw, sh) = (3840u32, 2160u32);
        let (n, ultimos) = (30usize, 5usize);
        println!(
            "
Calidad 1080p → 4K (PSNR de luma en dB, últimos {ultimos} de {n} cuadros, sin bordes ni HUD):
"
        );
        let motores = motores();
        println!(
            "| Escena | Bilineal (visor sin FSR) |{}
|---|---|{}",
            motores.iter().map(|c| format!(" {} + flujo |", c.nombre())).collect::<String>(),
            "---|".repeat(motores.len())
        );
        for (nombre, paneo) in [("Quieta", (0.0f32, 0.0f32)), ("Paneo (3,5; −1,25) px/cuadro", PANEO)] {
            let entradas: Vec<Vec<u8>> = (0..n)
                .map(|i| prueba::patron(ew, eh, paneo.0 * i as f32, paneo.1 * i as f32, 2))
                .collect();
            let referencias: Vec<Vec<u8>> = (n - ultimos..n)
                .map(|i| {
                    prueba::patron(sw, sh, paneo.0 * 2.0 * i as f32, paneo.1 * 2.0 * i as f32, 1)
                })
                .collect();
            let (uw, uh) = (sw as usize, sh as usize);
            let bil = (n - ultimos..n)
                .zip(&referencias)
                .map(|(i, r)| psnr(&bilineal(&entradas[i], (ew, eh), (sw, sh)), r, uw, uh))
                .sum::<f64>()
                / ultimos as f64;
            let mut fila = format!("| {nombre} | {bil:.2} |");
            for cual in &motores {
                let d11 = prueba::d3d11().map_err(|e| e.to_string())?;
                let mut e = cual.escalador(&d11)?;
                e.preparar((ew, eh), (sw, sh))?;
                let mut suma = 0.0;
                for (i, f) in entradas.iter().enumerate() {
                    prueba::subir(&e, f, ew);
                    e.procesar(i == 0, 16.7)?;
                    if i >= n - ultimos {
                        let (s, _, _) = prueba::leer(
                            e.dispositivo11(),
                            e.contexto11(),
                            e.textura_salida().ok_or("sin salida")?,
                            4,
                        )
                        .map_err(|e| e.to_string())?;
                        suma += psnr(&s, &referencias[i - (n - ultimos)], uw, uh);
                    }
                }
                fila += &format!(" {:.2} ({}) |", suma / ultimos as f64, e.version().unwrap_or("?"));
            }
            println!("{fila}");
        }
        Ok(())
    }

    pub fn main() {
        let casos = [
            ((1920u32, 1080u32), (2560u32, 1440u32)),
            ((1920, 1080), (3840, 2160)),
            ((1280, 720), (2560, 1440)),
        ];
        let total = CALENTAR + MEDIR;
        let mut filas = Vec::new();
        let mut ultimo: Option<Video> = None;
        for (entrada, salida) in casos {
            if ultimo.as_ref().is_none_or(|(e, _, _)| *e != entrada) {
                let t = Instant::now();
                let cuadros: Vec<Vec<u8>> = (0..total)
                    .map(|i| {
                        let (dx, dy) = posicion(i);
                        let mut f = prueba::patron(entrada.0, entrada.1, dx, dy, 1);
                        // Las escenas impares, más oscuras: el patrón es igual en todas partes y,
                        // si no, un salto a otra parte no se distinguiría de un paneo.
                        if (i / CORTE_CADA) % 2 == 1 {
                            f.iter_mut().for_each(|b| *b /= 2);
                        }
                        f
                    })
                    .collect();
                let mut d = Detector::default();
                let cortes: Vec<bool> = cuadros
                    .iter()
                    .map(|f| {
                        let l = luma(f);
                        d.es_corte(Huella::de_luma(&l, entrada.0 as usize, entrada.1 as usize, entrada.0 as usize, 1))
                    })
                    .collect();
                eprintln!(
                    "video sintético {}×{}: {} cuadros, {} cortes detectados (esperados {}), {:.1} s",
                    entrada.0,
                    entrada.1,
                    total,
                    cortes.iter().filter(|&&c| c).count(),
                    total.div_ceil(CORTE_CADA),
                    t.elapsed().as_secs_f64()
                );
                ultimo = Some((entrada, cuadros, cortes));
            }
            let (_, cuadros, cortes) = ultimo.as_ref().unwrap();
            for cual in motores() {
                match medir(entrada, salida, cual, cuadros, cortes) {
                    Ok(f) => filas.push(f),
                    Err(e) => eprintln!("{entrada:?} → {salida:?} {}: {e}", cual.nombre()),
                }
            }
        }
        println!(
            "\n{MEDIR} cuadros medidos por caso (tras {CALENTAR} de calentamiento); ms de GPU por cuadro, mediana / p95.\n"
        );
        println!(
            "| Caso | FSR | Crear (ms) | Flujo (ms) | FSR (ms) | Total (ms) | Memoria FSR (MB) | Flujo + compartidas (MB) | Proceso Δ (MB) |"
        );
        println!("|---|---|---|---|---|---|---|---|---|");
        for f in &filas {
            println!(
                "| {} | {} | {:.0} | {:.2} / {:.2} | {:.2} / {:.2} | {:.2} / {:.2} | {:.0} | {:.0} | {:.0} |",
                f.caso,
                f.version,
                f.crear_ms,
                f.flujo.0,
                f.flujo.1,
                f.fsr.0,
                f.fsr.1,
                f.total.0,
                f.total.1,
                mb(f.mem_fsr),
                mb(f.mem_flujo + f.mem_compartidas),
                mb(f.mem_proceso),
            );
        }
        if std::env::args().any(|a| a == "--calidad")
            && let Err(e) = calidad()
        {
            eprintln!("calidad: {e}");
        }
    }
}
