//! Cuánto gasta el motor de las extensiones con código: memoria al cargar el ejemplo de la guía,
//! CPU en reposo (10 s sin eventos) y CPU por evento. Usa una carpeta temporal; no toca los datos
//! de la app.
//!
//! ```text
//! cargo run --release -p chiaki-extensiones-codigo --example reposo
//! ```

use std::path::Path;
use std::time::{Duration, Instant};

use chiaki_extensiones::instalar::{self, Origen};
use chiaki_extensiones::{paquete, registro};
use chiaki_extensiones_codigo as codigo;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

/// El tiempo de CPU de este proceso (usuario + núcleo), con todos sus hilos.
#[cfg(windows)]
fn cpu() -> Duration {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let (mut a, mut b, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: el pseudo-handle del proceso actual siempre vale; los FILETIME son locales.
    if unsafe { GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut k, &mut u) }.is_err() {
        return Duration::ZERO;
    }
    let n = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    Duration::from_nanos((n(k) + n(u)) * 100)
}

#[cfg(not(windows))]
fn cpu() -> Duration {
    Duration::ZERO
}

/// El conjunto de trabajo y la memoria virtual (en Windows, la privada) del proceso.
fn memoria(s: &mut System) -> (u64, u64) {
    let pid = Pid::from_u32(std::process::id());
    s.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), true, ProcessRefreshKind::new().with_memory());
    s.process(pid).map_or((0, 0), |p| (p.memory(), p.virtual_memory()))
}

fn mib(b: u64) -> f64 {
    b as f64 / 1024.0 / 1024.0
}

fn main() {
    let base = std::env::temp_dir().join(format!("axolot-reposo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let ejemplo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/extensiones/ejemplo-codigo/paquete");
    let p = paquete::analizar_bytes(&paquete::empaquetar(&ejemplo).expect("empaquetar")).expect("el ejemplo vale");
    instalar::instalar_en(&base, &p, Origen::Archivo).expect("instalar");
    let id = p.manifiesto.id.clone();

    let mut s = System::new();
    let (m0, p0) = memoria(&mut s);
    for vuelta in ["sin caché (compila)", "con caché"] {
        let desde = Instant::now();
        codigo::recargar(codigo::cargas_de(&registro::cargar_de(&base, false), &base));
        while codigo::estado(&id) != Some(codigo::Estado::Corriendo) {
            assert!(desde.elapsed() < Duration::from_secs(60), "{:?}", codigo::estado(&id));
            std::thread::sleep(Duration::from_millis(5));
        }
        println!("cargar el ejemplo ({vuelta}): {} ms", desde.elapsed().as_millis());
        if vuelta.starts_with("sin") {
            // Descargarla y volver a cargarla: la segunda vez sale de la caché.
            codigo::recargar(Vec::new());
            while codigo::estado(&id).is_some() {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
    std::thread::sleep(Duration::from_secs(1));
    let (m1, p1) = memoria(&mut s);
    let c0 = cpu();
    std::thread::sleep(Duration::from_secs(10));
    let c1 = cpu();
    let (m2, p2) = memoria(&mut s);
    println!("memoria antes del motor: {:.1} MiB (privada {:.1})", mib(m0), mib(p0));
    println!(
        "con el ejemplo corriendo: {:.1} MiB (+{:.1}; privada {:.1}, +{:.1})",
        mib(m1),
        mib(m1.saturating_sub(m0)),
        mib(p1),
        mib(p1.saturating_sub(p0))
    );
    println!("CPU en reposo, 10 s: {} µs", (c1 - c0).as_micros());
    println!("tras 10 s en reposo: {:.1} MiB (privada {:.1})", mib(m2), mib(p2));

    // 60 clips de a uno (la cola guarda 64): cuánto CPU cuesta cada evento.
    let n = 60;
    let c2 = cpu();
    let desde = Instant::now();
    for _ in 0..n {
        codigo::enviar(codigo::Evento::ClipGuardado { archivo: "clip.mp4".into(), segundos: 30, juego: None });
    }
    // Cada 5 clips avisa, pero son 5 avisos por minuto como mucho.
    let mut avisos = 0;
    while avisos < 5 || desde.elapsed() < Duration::from_secs(1) {
        assert!(desde.elapsed() < Duration::from_secs(30), "{avisos} avisos");
        avisos += codigo::tomar_avisos().len();
        std::thread::sleep(Duration::from_millis(10));
    }
    let c3 = cpu();
    let (m3, p3) = memoria(&mut s);
    println!(
        "{n} eventos: {} ms de CPU en total (~{} µs por evento, con el almacén escrito cada vez); descartados: {}",
        (c3 - c2).as_millis(),
        (c3 - c2).as_micros() / n,
        codigo::descartados()
    );
    println!("después de los eventos: {:.1} MiB (privada {:.1})", mib(m3), mib(p3));
    codigo::parar();
    std::thread::sleep(Duration::from_millis(200));
    let _ = std::fs::remove_dir_all(&base);
}
