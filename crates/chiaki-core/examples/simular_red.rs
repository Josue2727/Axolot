//! Simulador de red del Remote Play, sin consola.
//!
//! Una consola falsa en loopback hace el saludo de Takion y manda video como la PS5: cuadros
//! partidos en unidades con FEC (el mismo Reed-Solomon), con pérdida, ráfagas, desorden y
//! jitter a elección. Del otro lado corre lo de verdad: `Takion` (socket, hilo que recibe,
//! cola de reordenamiento) y `VideoReceiver` (FEC y armado de cuadros). Al final dice cuántos
//! paquetes y cuadros llegaron, cuántos se podían recuperar, la latencia de cada cuadro y la
//! CPU del hilo que recibe.
//!
//! ```text
//! cargo run --release -p chiaki-core --example simular_red -- --perdida 0.01 --rafaga 3 --jitter 4
//!   --segundos N   (10)    --mbps M  (30)   --fps F (60)   --fec R (0.25, unidades FEC por cuadro)
//!   --perdida P    (0)     probabilidad de perder un paquete (en promedio, contando las ráfagas)
//!   --rafaga L     (1)     paquetes seguidos que se pierden en cada pérdida
//!   --jitter MS    (0)     retraso al azar de 0 a MS por paquete
//!   --reorden P    (0)     probabilidad de que un paquete llegue de 1 a 3 ms tarde (desordenado)
//!   --reparto R    (0.5)   parte del intervalo entre cuadros en que se manda cada cuadro
//!   --clave N      (0)     un cuadro clave (8 veces más grande) cada N cuadros; 0 = solo el primero
//!   --carga N      (0)     otro proceso con N hilos que ocupan la CPU (como un juego abierto)
//!   --semilla S    (1)     --log ARCHIVO   el log del receptor, como el de la app (nivel info)
//! ```
//!
//! Solo usa loopback (127.0.0.1): no habla con ninguna consola ni cuenta.

use std::collections::BinaryHeap;
use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chiaki_core::estadisticasred::EstadisticasRed;
use chiaki_core::fec;
use chiaki_core::takion::{DisableAudioVideo, Takion, TakionConnectInfo, TakionEvent};
use chiaki_core::video::VideoProfile;
use chiaki_core::videoreceiver::{VideoReceiver, VideoReceiverCallbacks};
use chiaki_core::Codec;

/// Bytes de cada unidad de video (con los 2 del relleno), como los de la PS5 con MTU 1500.
const UNIDAD: usize = 1400;
const CABECERA_PERFIL: [u8; 16] = [0xaa; 16];

#[derive(Clone)]
struct Opciones {
    segundos: f64,
    mbps: f64,
    fps: f64,
    fec: f64,
    perdida: f64,
    rafaga: u32,
    jitter_ms: f64,
    reorden: f64,
    reparto: f64,
    clave: u32,
    carga: u32,
    semilla: u64,
    log: Option<String>,
}

fn opciones() -> Opciones {
    let mut o = Opciones {
        segundos: 10.0,
        mbps: 30.0,
        fps: 60.0,
        fec: 0.25,
        perdida: 0.0,
        rafaga: 1,
        jitter_ms: 0.0,
        reorden: 0.0,
        reparto: 0.5,
        clave: 0,
        carga: 0,
        semilla: 1,
        log: None,
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        let v = args.get(i + 1).cloned().unwrap_or_default();
        let num = || v.parse::<f64>().unwrap_or_else(|_| panic!("{} needs a number", args[i]));
        match args[i].as_str() {
            "--segundos" => o.segundos = num(),
            "--mbps" => o.mbps = num(),
            "--fps" => o.fps = num(),
            "--fec" => o.fec = num(),
            "--perdida" => o.perdida = num(),
            "--rafaga" => o.rafaga = num().max(1.0) as u32,
            "--jitter" => o.jitter_ms = num(),
            "--reorden" => o.reorden = num(),
            "--reparto" => o.reparto = num().clamp(0.01, 1.0),
            "--clave" => o.clave = num() as u32,
            "--carga" => o.carga = num() as u32,
            "--semilla" => o.semilla = num() as u64,
            "--log" => o.log = Some(v.clone()),
            "--solo-carga" => {
                o.carga = num() as u32;
                o.log = Some("--solo-carga".into());
            }
            otro => panic!("unknown option {otro}"),
        }
        i += 2;
    }
    o
}

/// xorshift64*: determinista, para que antes y después vean la misma red.
struct Azar(u64);

impl Azar {
    fn sig(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn uno(&mut self) -> f64 {
        (self.sig() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Cabecera de corte H.265 de 9 bytes: código de inicio, NAL y lo justo para que el analizador
/// del receptor lo lea como un cuadro clave (IDR, tipo I) o un cuadro P que usa el anterior.
const CABECERA_I: [u8; 9] = [0, 0, 0, 1, 0x28, 0x01, 0xae, 0xff, 0xff];
const CABECERA_P: [u8; 9] = [0, 0, 0, 1, 0x02, 0x01, 0xd0, 0x17, 0x80];

/// Contenido del cuadro `n`: la cabecera, el número y luego bytes sin ceros. Si falta el
/// cuadro anterior, el receptor puede cambiar la referencia dentro de la cabecera: por eso
/// se compara lo que sigue a ella.
fn contenido(n: u32, largo: usize, clave: bool) -> Vec<u8> {
    let mut v = Vec::with_capacity(largo);
    v.extend_from_slice(if clave { &CABECERA_I } else { &CABECERA_P });
    v.extend_from_slice(&n.to_le_bytes());
    let mut a = Azar(0x9e37_79b9_7f4a_7c15 ^ (n as u64 + 1));
    while v.len() < largo {
        v.push((a.sig() >> 56) as u8 | 1);
    }
    v.truncate(largo);
    v
}

/// Un paquete listo para salir: cuándo, de qué cuadro y sus bytes.
struct Salida {
    cuando: Instant,
    orden: u64,
    bytes: Vec<u8>,
}

impl PartialEq for Salida {
    fn eq(&self, o: &Self) -> bool {
        self.orden == o.orden
    }
}
impl Eq for Salida {}
impl PartialOrd for Salida {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Salida {
    // BinaryHeap saca el mayor: el que sale antes es el «mayor».
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        o.cuando.cmp(&self.cuando).then(o.orden.cmp(&self.orden))
    }
}

/// Lo que la consola falsa sabe de cada cuadro.
#[derive(Clone, Default)]
struct Cuadro {
    inicio: Option<Instant>,
    largo: usize,
    clave: bool,
    fec: u32,
    perdidas_fuente: u32,
    perdidas: u32,
}

/// Lo que vio el receptor de cada cuadro.
#[derive(Clone, Copy, PartialEq)]
enum Llegada {
    Intacto(Instant),
    Danado,
}

fn armar_paquete(
    indice: u16,
    cuadro: u16,
    unidad: u16,
    total: u16,
    fec: u16,
    key_pos: u32,
    datos: &[u8],
) -> Vec<u8> {
    let mut b = vec![0u8; 1 + 0x14 + datos.len()];
    b[0] = 2; // video
    let av = &mut b[1..];
    av[0..2].copy_from_slice(&indice.to_be_bytes());
    av[2..4].copy_from_slice(&cuadro.to_be_bytes());
    let dword = ((unidad as u32) << 0x15) | (((total as u32) - 1) << 0xa) | fec as u32;
    av[4..8].copy_from_slice(&dword.to_be_bytes());
    av[8] = 6;
    av[0xd..0x11].copy_from_slice(&key_pos.to_be_bytes());
    av[0x14..].copy_from_slice(datos);
    b
}

/// Saludo de Takion del lado de la consola (INIT → INIT_ACK, COOKIE → COOKIE_ACK).
fn saludo(sock: &UdpSocket) -> SocketAddr {
    let mut buf = [0u8; 1500];
    let (n, desde) = sock.recv_from(&mut buf).expect("init");
    assert!(n >= 0x21 && buf[0] == 0 && buf[0xd] == 1, "expected INIT");
    let tag_local = u32::from_be_bytes(buf[0x11..0x15].try_into().unwrap());
    let mut ack = [0u8; 0x41];
    ack[1..5].copy_from_slice(&tag_local.to_be_bytes());
    ack[0xd] = 2;
    ack[0xf..0x11].copy_from_slice(&(0x34u16).to_be_bytes());
    ack[0x11..0x15].copy_from_slice(&0x1234_5678u32.to_be_bytes());
    ack[0x15..0x19].copy_from_slice(&0x19000u32.to_be_bytes());
    ack[0x19..0x1b].copy_from_slice(&0x64u16.to_be_bytes());
    ack[0x1b..0x1d].copy_from_slice(&0x64u16.to_be_bytes());
    sock.send_to(&ack, desde).unwrap();
    let (n, _) = sock.recv_from(&mut buf).expect("cookie");
    assert!(n > 0x11 && buf[0xd] == 0xa, "expected COOKIE");
    let mut ack = [0u8; 0x11];
    ack[1..5].copy_from_slice(&tag_local.to_be_bytes());
    ack[0xd] = 0xb;
    ack[0xf..0x11].copy_from_slice(&4u16.to_be_bytes());
    sock.send_to(&ack, desde).unwrap();
    desde
}

/// Espera hasta `t` (duerme si falta mucho, gira lo último para no pasarse).
fn esperar_hasta(t: Instant) {
    loop {
        let ahora = Instant::now();
        if ahora >= t {
            return;
        }
        let falta = t - ahora;
        if falta > Duration::from_micros(2500) {
            std::thread::sleep(falta - Duration::from_micros(2000));
        } else {
            std::thread::yield_now();
        }
    }
}

/// La consola falsa: arma los cuadros, aplica la red y los manda a su hora.
fn consola(
    o: &Opciones,
    sock: UdpSocket,
    destino: SocketAddr,
    cuadros: Arc<Mutex<Vec<Cuadro>>>,
    pedir_clave: &AtomicBool,
) -> (u64, u64) {
    let mut azar = Azar(o.semilla.wrapping_mul(0x9e37_79b9) | 1);
    let n_cuadros = (o.segundos * o.fps) as u32;
    let intervalo = Duration::from_secs_f64(1.0 / o.fps);
    let promedio = o.mbps * 1e6 / 8.0 / o.fps;
    let max_unidades = 256usize;
    let mut cola = BinaryHeap::new();
    let mut orden = 0u64;
    let mut indice = 0u16;
    let mut key_pos = 0u32;
    let mut en_rafaga = 0u32;
    let mut enviados = 0u64;
    let mut perdidos = 0u64;
    let t0 = Instant::now() + Duration::from_millis(50);
    let prob_inicio = o.perdida / o.rafaga as f64;

    for n in 1..=n_cuadros {
        let inicio = t0 + intervalo * (n - 1);
        // Cuadros listos un poco antes de su hora; mientras, sale lo que ya toca.
        while let Some(s) = cola.peek() {
            let s: &Salida = s;
            if s.cuando > inicio {
                break;
            }
            let s = cola.pop().unwrap();
            esperar_hasta(s.cuando);
            let _ = sock.send_to(&s.bytes, destino);
        }

        // Como la PS5: si el receptor pidió un cuadro clave, el próximo lo es.
        let clave = pedir_clave.swap(false, Ordering::Relaxed) || n == 1 || (o.clave > 0 && n % o.clave == 0);
        let factor = if clave { 8.0 } else { 0.6 + 0.8 * azar.uno() };
        let tope = (max_unidades as f64 / (1.0 + o.fec)) as usize * (UNIDAD - 2);
        let mut largo = ((promedio * factor) as usize).clamp(64, tope);
        // Takion descarta los paquetes de video con menos de 4 bytes de datos (como chiaki):
        // que la última unidad fuente no quede tan chica.
        if (1..16).contains(&(largo % (UNIDAD - 2))) {
            largo += 16;
        }
        let datos = contenido(n, largo, clave);
        let k = largo.div_ceil(UNIDAD - 2);
        let m = ((k as f64 * o.fec).ceil() as usize).max(1);

        // Unidades fuente: [relleno u16][datos]; todas miden UNIDAD con el relleno.
        let mut unidades: Vec<Vec<u8>> = datos
            .chunks(UNIDAD - 2)
            .map(|c| {
                let mut u = Vec::with_capacity(UNIDAD);
                u.extend_from_slice(&((UNIDAD - 2 - c.len()) as u16).to_be_bytes());
                u.extend_from_slice(c);
                u
            })
            .collect();
        let mut marco = vec![0u8; (k + m) * UNIDAD];
        for (i, u) in unidades.iter().enumerate() {
            marco[i * UNIDAD..i * UNIDAD + u.len()].copy_from_slice(u);
        }
        fec::encode(&mut marco, UNIDAD, UNIDAD, k as u32, m as u32).unwrap();
        for i in 0..m {
            unidades.push(marco[(k + i) * UNIDAD..(k + i + 1) * UNIDAD].to_vec());
        }

        let total = (k + m) as u16;
        let reparto = intervalo.mul_f64(o.reparto);
        let mut info = Cuadro {
            inicio: Some(inicio),
            largo,
            clave,
            fec: m as u32,
            ..Default::default()
        };
        for (u, datos_u) in unidades.iter().enumerate() {
            let paquete = armar_paquete(
                indice,
                n as u16,
                u as u16,
                total,
                m as u16,
                key_pos,
                datos_u,
            );
            indice = indice.wrapping_add(1);
            key_pos = key_pos.wrapping_add(datos_u.len() as u32);
            enviados += 1;
            // Pérdida en ráfagas: cada pérdida se lleva `rafaga` paquetes seguidos.
            let perdido = if en_rafaga > 0 {
                en_rafaga -= 1;
                true
            } else if azar.uno() < prob_inicio {
                en_rafaga = o.rafaga - 1;
                true
            } else {
                false
            };
            if perdido {
                perdidos += 1;
                info.perdidas += 1;
                if u < k {
                    info.perdidas_fuente += 1;
                }
                continue;
            }
            let mut cuando = inicio + reparto.mul_f64(u as f64 / total as f64);
            if o.jitter_ms > 0.0 {
                cuando += Duration::from_secs_f64(azar.uno() * o.jitter_ms / 1000.0);
            }
            if o.reorden > 0.0 && azar.uno() < o.reorden {
                cuando += Duration::from_secs_f64((1.0 + 2.0 * azar.uno()) / 1000.0);
            }
            orden += 1;
            cola.push(Salida { cuando, orden, bytes: paquete });
        }
        cuadros.lock().unwrap()[n as usize] = info;
    }
    while let Some(s) = cola.pop() {
        esperar_hasta(s.cuando);
        let _ = sock.send_to(&s.bytes, destino);
    }
    (enviados, perdidos)
}

/// Ciclos de CPU del hilo actual (QueryThreadCycleTime: exacto; GetThreadTimes va por tics
/// de 15,6 ms y no sirve para tiempos tan cortos).
#[cfg(windows)]
fn ciclos_del_hilo() -> u64 {
    use windows::Win32::System::Threading::GetCurrentThread;
    use windows::Win32::System::WindowsProgramming::QueryThreadCycleTime;
    let mut c = 0u64;
    // SAFETY: pseudo-handle del hilo actual y un u64 válido.
    let _ = unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut c) };
    c
}

#[cfg(not(windows))]
fn ciclos_del_hilo() -> u64 {
    0
}

/// Ciclos por µs de este equipo: 50 ms girando en este hilo.
fn ciclos_por_us() -> f64 {
    let (c0, t0) = (ciclos_del_hilo(), Instant::now());
    while t0.elapsed() < Duration::from_millis(50) {
        std::hint::spin_loop();
    }
    (ciclos_del_hilo() - c0) as f64 / t0.elapsed().as_secs_f64() / 1e6
}

/// Como la app al abrir: temporizador de 1 ms (chiaki-plus/rendimiento.rs) y prioridad alta
/// del proceso (chiaki-app/main.rs).
#[cfg(windows)]
fn como_la_app() {
    use windows::Win32::System::Threading::{GetCurrentProcess, SetPriorityClass, HIGH_PRIORITY_CLASS};
    // SAFETY: llamadas sin punteros sobre el pseudo-handle del proceso actual.
    unsafe {
        windows::Win32::Media::timeBeginPeriod(1);
        let _ = SetPriorityClass(GetCurrentProcess(), HIGH_PRIORITY_CLASS);
    }
}

#[cfg(not(windows))]
fn como_la_app() {}

/// El proceso de la carga: N hilos girando con prioridad normal durante `segundos`.
fn solo_carga(o: &Opciones) {
    let fin = Instant::now() + Duration::from_secs_f64(o.segundos);
    let hilos: Vec<_> = (0..o.carga)
        .map(|_| {
            std::thread::spawn(move || {
                let mut x = 1u64;
                while Instant::now() < fin {
                    for _ in 0..10_000 {
                        x = x.wrapping_mul(6364136223846793005).wrapping_add(1);
                    }
                    std::hint::black_box(x);
                }
            })
        })
        .collect();
    for h in hilos {
        let _ = h.join();
    }
}

fn percentil(v: &[f64], p: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v[((v.len() - 1) as f64 * p).round() as usize]
}

fn main() {
    let o = opciones();
    if o.log.as_deref() == Some("--solo-carga") {
        solo_carga(&o);
        return;
    }
    como_la_app();
    if let Some(ruta) = &o.log {
        let archivo = std::fs::File::create(ruta).expect("log file");
        tracing_subscriber::fmt()
            .with_ansi(false)
            .with_env_filter(tracing_subscriber::EnvFilter::new("info"))
            .with_writer(Mutex::new(archivo))
            .init();
    }

    let carga = (o.carga > 0).then(|| {
        std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--solo-carga", &o.carga.to_string(), "--segundos", &(o.segundos + 2.0).to_string()])
            .spawn()
            .expect("load process")
    });

    let n_cuadros = (o.segundos * o.fps) as usize;
    let cuadros = Arc::new(Mutex::new(vec![Cuadro::default(); n_cuadros + 1]));
    let llegadas: Arc<Mutex<Vec<Option<Llegada>>>> = Arc::new(Mutex::new(vec![None; n_cuadros + 1]));
    let paquetes = Arc::new(AtomicU64::new(0));
    let cpu_inicio = Arc::new(AtomicU64::new(u64::MAX));
    let cpu_ultimo = Arc::new(AtomicU64::new(0));
    let informes = Arc::new(AtomicU64::new(0));
    let pedidos_idr = Arc::new(AtomicU64::new(0));
    let pedir_clave = Arc::new(AtomicBool::new(false));

    // El receptor entrega cada cuadro copiado (como la app); otro hilo lo revisa.
    let (tx, rx) = mpsc::channel::<(Vec<u8>, Instant)>();
    let tx = Mutex::new(tx);
    let revisor = {
        let llegadas = Arc::clone(&llegadas);
        let cuadros = Arc::clone(&cuadros);
        std::thread::spawn(move || {
            for (datos, cuando) in rx {
                if datos.len() < 13 || datos == CABECERA_PERFIL {
                    continue;
                }
                let n = u32::from_le_bytes(datos[9..13].try_into().unwrap()) as usize;
                let mut ll = llegadas.lock().unwrap();
                if n == 0 || n >= ll.len() {
                    continue;
                }
                let c = cuadros.lock().unwrap()[n].clone();
                ll[n] = Some(if datos[9..] == contenido(n as u32, c.largo, c.clave)[9..] {
                    Llegada::Intacto(cuando)
                } else {
                    Llegada::Danado
                });
            }
        })
    };

    let receptor = {
        let informes = Arc::clone(&informes);
        let pedidos_idr = Arc::clone(&pedidos_idr);
        let pedir_clave = Arc::clone(&pedir_clave);
        Arc::new(VideoReceiver::new(
            Codec::H265,
            true,
            None,
            VideoReceiverCallbacks {
                video_sample: Some(Arc::new(move |datos: &[u8], _perdidos, _recuperado| {
                    let _ = tx.lock().unwrap().send((datos.to_vec(), Instant::now()));
                    true
                })),
                send_corrupt_frame: Some(Arc::new(move |_, _| {
                    informes.fetch_add(1, Ordering::Relaxed);
                    Ok(())
                })),
                send_idr_request: Some(Arc::new(move || {
                    pedidos_idr.fetch_add(1, Ordering::Relaxed);
                    pedir_clave.store(true, Ordering::Relaxed);
                    Ok(())
                })),
                video_fec_failure: None,
            },
        ))
    };
    receptor.stream_info(vec![VideoProfile {
        width: 1920,
        height: 1080,
        header: CABECERA_PERFIL.to_vec(),
    }]);

    let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
    let addr = sock.local_addr().unwrap();
    let callback = {
        let receptor = Arc::clone(&receptor);
        let paquetes = Arc::clone(&paquetes);
        let cpu_inicio = Arc::clone(&cpu_inicio);
        let cpu_ultimo = Arc::clone(&cpu_ultimo);
        Arc::new(move |ev: TakionEvent| {
            if let TakionEvent::Av(p) = ev {
                if cpu_inicio.load(Ordering::Relaxed) == u64::MAX {
                    cpu_inicio.store(ciclos_del_hilo(), Ordering::Relaxed);
                }
                receptor.av_packet(&p);
                let n = paquetes.fetch_add(1, Ordering::Relaxed) + 1;
                if n.is_multiple_of(64) {
                    cpu_ultimo.store(ciclos_del_hilo(), Ordering::Relaxed);
                }
            }
        })
    };
    let mut takion = Takion::connect(
        TakionConnectInfo {
            host: addr,
            ip_dontfrag: false,
            callback,
            disable_audio_video: DisableAudioVideo::NoneDisabled,
            enable_crypt: false,
            enable_dualsense: false,
            protocol_version: 12,
            av_reorder_timeout_us: 0,
        },
        None,
    )
    .expect("takion");
    let destino = saludo(&sock);
    std::thread::sleep(Duration::from_millis(100));

    let t = Instant::now();
    let (enviados, perdidos) = consola(&o, sock, destino, Arc::clone(&cuadros), &pedir_clave);
    std::thread::sleep(Duration::from_millis(300));
    let duracion = t.elapsed();
    // La misma línea que la app escribe en su log cada 10 s.
    let red = EstadisticasRed {
        video: takion.estadisticas_video(),
        receptor: receptor.estadisticas(),
        paquetes_audio: takion.paquetes_audio(),
        reenvios: takion.reenvios(),
        perdida_informada: 0.0,
    };
    takion.close();
    // Takion guarda el callback (y con él al receptor y el canal): soltarlo cierra el canal.
    drop(takion);
    drop(receptor);
    let _ = revisor.join();
    if let Some(mut c) = carga {
        let _ = c.kill();
        let _ = c.wait();
    }

    let cuadros = cuadros.lock().unwrap();
    let llegadas = llegadas.lock().unwrap();
    let mut recuperables = 0;
    let mut con_perdida_recuperable = 0;
    let mut intactos = 0;
    let mut intactos_con_perdida = 0;
    let mut danados = 0;
    let mut faltan_recuperables = 0;
    let mut latencias = Vec::new();
    let mut latencias_perdida = Vec::new();
    let mut ultimo_intacto: Option<Instant> = None;
    let mut mayor_hueco = 0.0f64;
    for n in 1..=n_cuadros {
        let c = &cuadros[n];
        let recuperable = c.perdidas <= c.fec;
        if recuperable {
            recuperables += 1;
            if c.perdidas_fuente > 0 {
                con_perdida_recuperable += 1;
            }
        }
        match llegadas[n] {
            Some(Llegada::Intacto(cuando)) => {
                intactos += 1;
                if let Some(u) = ultimo_intacto {
                    mayor_hueco = mayor_hueco.max(cuando.saturating_duration_since(u).as_secs_f64() * 1000.0);
                }
                ultimo_intacto = Some(cuando);
                let ms = (cuando - c.inicio.unwrap()).as_secs_f64() * 1000.0;
                latencias.push(ms);
                if c.perdidas > 0 {
                    intactos_con_perdida += 1;
                    latencias_perdida.push(ms);
                }
            }
            Some(Llegada::Danado) => danados += 1,
            None if recuperable => faltan_recuperables += 1,
            None => {}
        }
    }
    latencias.sort_by(f64::total_cmp);
    latencias_perdida.sort_by(f64::total_cmp);
    let recibidos = paquetes.load(Ordering::Relaxed);
    let ciclos = cpu_ultimo.load(Ordering::Relaxed).saturating_sub(cpu_inicio.load(Ordering::Relaxed));
    let cpu = ciclos as f64 / ciclos_por_us();

    println!(
        "net\tloss {:.2}% burst {} jitter {} ms reorder {:.1}% | {} Mbps {} fps fec {:.0}% | {:.1} s",
        o.perdida * 100.0,
        o.rafaga,
        o.jitter_ms,
        o.reorden * 100.0,
        o.mbps,
        o.fps,
        o.fec * 100.0,
        duracion.as_secs_f64()
    );
    println!(
        "packets\tsent {enviados}\tlost on the way {perdidos}\treached the app {recibidos}\tdropped inside {}",
        (enviados - perdidos).saturating_sub(recibidos)
    );
    println!(
        "frames\tsent {n_cuadros}\trecoverable {recuperables} ({con_perdida_recuperable} need FEC)\tintact {intactos} ({intactos_con_perdida} after a loss)\tcorrupt {danados}\tmissing but recoverable {faltan_recuperables}"
    );
    println!(
        "latency\tall frames p50 {:.2} p95 {:.2} p99 {:.2} max {:.2} ms\tframes with a loss p50 {:.2} p95 {:.2} max {:.2} ms	longest freeze {:.1} ms",
        percentil(&latencias, 0.5),
        percentil(&latencias, 0.95),
        percentil(&latencias, 0.99),
        latencias.last().copied().unwrap_or(0.0),
        percentil(&latencias_perdida, 0.5),
        percentil(&latencias_perdida, 0.95),
        latencias_perdida.last().copied().unwrap_or(0.0),
        mayor_hueco,
    );
    println!("log\t{}", red.linea());
    println!(
        "cpu\treceive thread {:.1} ms\t{:.2} us/packet\tcorrupt-frame reports {}\tIDR requests {}",
        cpu / 1000.0,
        cpu / recibidos.max(1) as f64,
        informes.load(Ordering::Relaxed),
        pedidos_idr.load(Ordering::Relaxed)
    );
}
