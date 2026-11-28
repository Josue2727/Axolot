// SPDX-License-Identifier: AGPL-3.0-only
// Extra: Axolot en Linux.
//! El audio de la capturadora: de su entrada de sonido a la salida predeterminada, con poco
//! retraso.
//!
//! Una capturadora HDMI USB es dos aparatos en uno: la cámara (V4L2) y una tarjeta de sonido.
//! La tarjeta se encuentra por el mismo puerto USB que el video (sysfs), así no hay que adivinar
//! por el nombre. Se abre con cpal (ALSA; con PipeWire, por su puente de ALSA), el mismo crate
//! que usa el audio de Remote Play.
//!
//! Para el retraso: lo que entra va a una cola corta y la salida la vacía. Si la cola crece más
//! de la cuenta (la salida va un pelo más lenta que la entrada), se tira lo más viejo.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use super::Compartido;
use crate::bloquear;

/// Frecuencia que se pide (la de HDMI y la de casi todas las salidas).
const FRECUENCIA: u32 = 48_000;
/// Cola normal: lo que se deja acumular antes de empezar a sonar (20 ms).
const COLA_NORMAL_MS: usize = 20;
/// Tope de la cola: por encima se tira lo más viejo (60 ms).
const COLA_TOPE_MS: usize = 60;
/// Bloque que se pide a la entrada y a la salida (10 ms a 48 kHz) si lo admiten.
const BLOQUE: u32 = 480;
/// Lo más que la cola se estira por el tamaño de los bloques (50 ms por bloque).
const BLOQUE_TOPE_MS: usize = 50;

/// Cola de muestras estéreo (f32 intercaladas) entre la entrada y la salida.
pub struct Cola {
    muestras: VecDeque<f32>,
    /// Muestras (no pares) que se dejan acumular antes de sonar.
    normal: usize,
    tope: usize,
    /// El bloque más grande que ha entrado o salido de una vez. Si la tarjeta trabaja con
    /// bloques grandes (25 ms es lo normal en ALSA sin pedir otra cosa), la cola tiene que dar
    /// para ellos: si no, se pasa la vida vaciándose y desbordándose.
    bloque: usize,
    bloque_tope: usize,
    /// Esperando a llenarse (al empezar o después de quedarse vacía).
    llenando: bool,
    pub tiradas: u64,
    /// Muestras entregadas a la salida (sin contar el silencio de relleno).
    pub sonadas: u64,
}

impl Cola {
    pub fn nueva(frecuencia: u32) -> Self {
        let por_ms = frecuencia as usize * 2 / 1000;
        Cola {
            muestras: VecDeque::with_capacity(por_ms * COLA_TOPE_MS * 2),
            normal: por_ms * COLA_NORMAL_MS,
            tope: por_ms * COLA_TOPE_MS,
            bloque: 0,
            bloque_tope: por_ms * BLOQUE_TOPE_MS,
            llenando: true,
            tiradas: 0,
            sonadas: 0,
        }
    }

    /// Mete muestras estéreo. Si se pasa del tope, tira las más viejas hasta lo normal.
    pub fn meter(&mut self, estereo: impl Iterator<Item = f32>) {
        let antes = self.muestras.len();
        self.muestras.extend(estereo);
        self.visto(self.muestras.len() - antes);
        if self.muestras.len() > self.tope() {
            let sobran = (self.muestras.len() - self.normal()) & !1;
            self.muestras.drain(..sobran);
            self.tiradas += sobran as u64;
        }
    }

    /// Llena `salida` (estéreo) con lo que haya, por `ganancia`; lo que falte, silencio.
    pub fn sacar(&mut self, salida: &mut [f32], ganancia: f32) {
        self.visto(salida.len());
        if self.llenando && self.muestras.len() < self.normal() {
            salida.fill(0.0);
            return;
        }
        self.llenando = false;
        // Se queda corta: después se vuelve a acumular un poco para no ir a trompicones.
        let corta = self.muestras.len() < salida.len();
        for m in salida.iter_mut() {
            *m = match self.muestras.pop_front() {
                Some(v) => {
                    self.sonadas += 1;
                    v * ganancia
                }
                None => 0.0,
            };
        }
        self.llenando = corta;
    }

    fn visto(&mut self, bloque: usize) {
        self.bloque = self.bloque.max(bloque.min(self.bloque_tope));
    }

    /// Lo que se acumula antes de sonar: 20 ms o un bloque, lo que sea más.
    fn normal(&self) -> usize {
        self.normal.max(self.bloque)
    }

    /// El tope: 60 ms o lo normal más dos bloques, lo que sea más.
    fn tope(&self) -> usize {
        self.tope.max(self.normal() + 2 * self.bloque)
    }

    pub fn largo(&self) -> usize {
        self.muestras.len()
    }
}

/// Bloques de 10 ms si la tarjeta los admite; si no, los suyos.
fn bloque_de(admite: &cpal::SupportedBufferSize) -> cpal::BufferSize {
    match admite {
        cpal::SupportedBufferSize::Range { min, max } if (*min..=*max).contains(&BLOQUE) => {
            cpal::BufferSize::Fixed(BLOQUE)
        }
        _ => cpal::BufferSize::Default,
    }
}

/// Volumen (0–100 %) y silencio → factor para las muestras. Curva cuadrática, como en Windows:
/// cada paso se oye parecido.
pub fn ganancia(volumen: u32, silencio: bool) -> f32 {
    let x = volumen.min(100) as f32 / 100.0;
    if silencio { 0.0 } else { x * x }
}

/// Pasa un bloque de `canales` canales intercalados a estéreo (mono se duplica; de más de dos
/// se toman los dos primeros).
pub fn a_estereo(bloque: &[f32], canales: usize) -> impl Iterator<Item = f32> + '_ {
    let canales = canales.max(1);
    bloque
        .chunks_exact(canales)
        .flat_map(move |c| [c[0], if canales > 1 { c[1] } else { c[0] }])
}

/// El identificador de ALSA (`/proc/asound/cardN/id`) de la tarjeta de sonido que comparte
/// aparato USB con `/dev/videoN`. `sys` es `/sys` (parámetro para las pruebas).
pub fn tarjeta_de(video: &Path, sys: &Path, proc_asound: &Path) -> Option<String> {
    let nodo = video.file_name()?;
    // …/usbX/1-2/1-2:1.0 (la interfaz de video) → 1-2 (el aparato entero).
    let interfaz =
        std::fs::canonicalize(sys.join("class/video4linux").join(nodo).join("device")).ok()?;
    let aparato = interfaz.parent()?;
    for interfaz in std::fs::read_dir(aparato).ok()?.flatten() {
        let sonido = interfaz.path().join("sound");
        for tarjeta in std::fs::read_dir(sonido).into_iter().flatten().flatten() {
            let nombre = tarjeta.file_name();
            let Some(nombre) = nombre.to_str().filter(|n| n.starts_with("card")) else {
                continue;
            };
            if let Ok(id) = std::fs::read_to_string(proc_asound.join(nombre).join("id")) {
                return Some(id.trim().to_owned());
            }
        }
    }
    None
}

/// ¿Es `nombre` (un dispositivo de cpal/ALSA) la tarjeta `id`? Se prefiere `plughw`, que
/// convierte formato y frecuencia si hace falta.
fn puntos(nombre: &str, buscada: &str) -> u8 {
    let n = nombre.to_lowercase();
    let b = buscada.to_lowercase();
    let de_la_tarjeta = n.contains(&format!("card={b}")) || n == b;
    match (de_la_tarjeta, n.contains(&b)) {
        (true, _) if n.starts_with("plughw:") => 4,
        (true, _) if n.starts_with("sysdefault:") => 3,
        (true, _) => 2,
        (false, true) => 1,
        _ => 0,
    }
}

/// Elige entre `nombres` la entrada de audio que mejor corresponde a `buscada`.
pub fn elegir_entrada<'a>(nombres: &'a [String], buscada: &str) -> Option<&'a String> {
    nombres
        .iter()
        .map(|n| (puntos(n, buscada), n))
        .filter(|(p, _)| *p > 0)
        .max_by_key(|(p, _)| *p)
        .map(|(_, n)| n)
}

/// Qué entrada buscar: lo que se pidió con `--audio`, o la tarjeta del mismo aparato USB.
fn buscada(preferida: Option<&str>, video: Option<&PathBuf>) -> Option<String> {
    if let Some(p) = preferida.map(str::trim).filter(|p| !p.is_empty()) {
        return Some(p.to_owned());
    }
    tarjeta_de(video?, Path::new("/sys"), Path::new("/proc/asound"))
}

/// El hilo de audio: abre la entrada de la capturadora y la salida predeterminada y las deja
/// sonando hasta que `comp.parar` se pone. Si algo falla o se desconecta, lo vuelve a intentar.
pub fn hilo_audio(comp: &Compartido, preferida: Option<&str>) {
    let mut ultimo_estado = String::new();
    // Se empieza pidiendo bloques cortos; si algo falla, se sigue con los de la tarjeta (hay
    // controladores que aceptan el tamaño y luego no lo sostienen).
    let mut bloques_cortos = true;
    while !comp.parado() {
        let video = bloquear(&comp.video).clone();
        let estado = match buscada(preferida, video.as_ref()) {
            None if video.is_none() => String::new(),
            None => "no sound card found for the capture card".to_owned(),
            Some(buscada) => match sonar(comp, &buscada, bloques_cortos) {
                Ok(()) => String::new(),
                Err(e) => {
                    bloques_cortos = false;
                    e
                }
            },
        };
        if estado != ultimo_estado && !estado.is_empty() {
            tracing::warn!("capture audio: {estado}");
        }
        *bloquear(&comp.audio_estado) = estado.clone();
        ultimo_estado = estado;
        esperar(comp, Duration::from_secs(1));
    }
}

fn esperar(comp: &Compartido, cuanto: Duration) {
    let fin = std::time::Instant::now() + cuanto;
    while !comp.parado() && std::time::Instant::now() < fin {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Abre entrada y salida y espera hasta que haya que parar o alguna de las dos falle.
fn sonar(comp: &Compartido, buscada: &str, bloques_cortos: bool) -> Result<(), String> {
    let host = cpal::default_host();
    let entradas: Vec<cpal::Device> = host.input_devices().map_err(|e| e.to_string())?.collect();
    let nombres: Vec<String> = entradas
        .iter()
        .map(|d| d.name().unwrap_or_default())
        .collect();
    let elegido = elegir_entrada(&nombres, buscada)
        .ok_or_else(|| format!("no audio input matches \"{buscada}\""))?
        .clone();
    let entrada = entradas
        .into_iter()
        .find(|d| d.name().is_ok_and(|n| n == elegido))
        .ok_or("the audio input disappeared")?;
    let salida = host
        .default_output_device()
        .ok_or("no default audio output")?;

    // Entrada: 48 kHz si la da; si no, lo que dé por defecto.
    let config_entrada = entrada
        .supported_input_configs()
        .map_err(|e| e.to_string())?
        .filter(|c| c.min_sample_rate().0 <= FRECUENCIA && c.max_sample_rate().0 >= FRECUENCIA)
        .max_by_key(|c| {
            (
                c.channels() == 2,
                c.sample_format() == cpal::SampleFormat::F32,
            )
        })
        .map(|c| c.with_sample_rate(cpal::SampleRate(FRECUENCIA)))
        .or_else(|| entrada.default_input_config().ok())
        .ok_or("the audio input has no usable format")?;
    let (bloque_entrada, bloque_salida) = if bloques_cortos {
        (
            bloque_de(config_entrada.buffer_size()),
            salida
                .default_output_config()
                .map_or(cpal::BufferSize::Default, |c| bloque_de(c.buffer_size())),
        )
    } else {
        (cpal::BufferSize::Default, cpal::BufferSize::Default)
    };
    let frecuencia = config_entrada.sample_rate().0;
    let canales = usize::from(config_entrada.channels());

    // Salida: estéreo a la misma frecuencia que la entrada (así no hay que remuestrear).
    let config_salida = cpal::StreamConfig {
        channels: 2,
        sample_rate: cpal::SampleRate(frecuencia),
        buffer_size: bloque_salida,
    };

    let cola = Arc::new(Mutex::new(Cola::nueva(frecuencia)));
    let fallo = Arc::new(AtomicBool::new(false));
    let al_fallar = |fallo: &Arc<AtomicBool>, que: &'static str| {
        let fallo = Arc::clone(fallo);
        move |e: cpal::StreamError| {
            // Un flujo roto repite el error hasta que se cierra: basta con el primero.
            if !fallo.swap(true, Ordering::Relaxed) {
                tracing::warn!("capture audio: {que} stream error: {e}");
            }
        }
    };

    let formato = config_entrada.sample_format();
    let config = cpal::StreamConfig {
        buffer_size: bloque_entrada,
        ..config_entrada.into()
    };
    macro_rules! entrada_de {
        ($tipo:ty, $a_f32:expr) => {{
            let cola = Arc::clone(&cola);
            let mut tmp: Vec<f32> = Vec::new();
            entrada.build_input_stream(
                &config,
                move |datos: &[$tipo], _: &cpal::InputCallbackInfo| {
                    tmp.clear();
                    tmp.extend(datos.iter().map($a_f32));
                    bloquear(&cola).meter(a_estereo(&tmp, canales));
                },
                al_fallar(&fallo, "input"),
                None,
            )
        }};
    }
    let flujo_entrada = match formato {
        cpal::SampleFormat::F32 => entrada_de!(f32, |v: &f32| *v),
        cpal::SampleFormat::I16 => entrada_de!(i16, |v: &i16| f32::from(*v) / 32768.0),
        cpal::SampleFormat::U16 => entrada_de!(u16, |v: &u16| (f32::from(*v) - 32768.0) / 32768.0),
        cpal::SampleFormat::I32 => entrada_de!(i32, |v: &i32| *v as f32 / 2_147_483_648.0),
        otro => return Err(format!("unsupported audio sample format {otro:?}")),
    }
    .map_err(|e| format!("could not open \"{elegido}\": {e}"))?;

    let flujo_salida = {
        let cola = Arc::clone(&cola);
        // El volumen y el silencio se leen en cada bloque: cambian en caliente.
        let comp_volumen = Arc::clone(&comp.volumen);
        let comp_silencio = Arc::clone(&comp.silencio);
        salida
            .build_output_stream(
                &config_salida,
                move |datos: &mut [f32], _: &cpal::OutputCallbackInfo| {
                    let g = ganancia(
                        comp_volumen.load(Ordering::Relaxed),
                        comp_silencio.load(Ordering::Relaxed),
                    );
                    bloquear(&cola).sacar(datos, g);
                },
                al_fallar(&fallo, "output"),
                None,
            )
            .map_err(|e| format!("could not open the audio output: {e}"))?
    };

    flujo_entrada.play().map_err(|e| e.to_string())?;
    flujo_salida.play().map_err(|e| e.to_string())?;
    tracing::info!(
        "capture audio: \"{elegido}\" -> \"{}\" at {frecuencia} Hz, {canales} ch ({formato:?}, blocks {bloque_entrada:?} in, {bloque_salida:?} out)",
        salida.name().unwrap_or_default()
    );
    *bloquear(&comp.audio_estado) = String::new();
    comp.audio_activo.store(true, Ordering::Relaxed);
    while !comp.parado() && !fallo.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(100));
    }
    comp.audio_activo.store(false, Ordering::Relaxed);
    let (sonadas, tiradas) = {
        let cola = bloquear(&cola);
        (cola.sonadas, cola.tiradas)
    };
    tracing::info!(
        "capture audio: {sonadas} samples played, {tiradas} dropped to keep the delay low"
    );
    if fallo.load(Ordering::Relaxed) {
        Err("audio stream failed".into())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_cola_espera_a_llenarse_y_tira_lo_viejo() {
        let mut cola = Cola::nueva(48_000);
        // 20 ms a 48 kHz estéreo = 1920 muestras; 60 ms = 5760.
        cola.meter(std::iter::repeat_n(0.5, 960));
        let mut salida = [1.0f32; 64];
        cola.sacar(&mut salida, 1.0);
        assert!(
            salida.iter().all(|m| *m == 0.0),
            "todavía llenándose: silencio"
        );
        assert_eq!(cola.largo(), 960);
        cola.meter(std::iter::repeat_n(0.5, 960));
        cola.sacar(&mut salida, 0.5);
        assert!(
            salida.iter().all(|m| *m == 0.25),
            "suena, con la ganancia aplicada"
        );
        // Si se pasa del tope, vuelve a lo normal tirando lo más viejo.
        for _ in 0..5 {
            cola.meter(std::iter::repeat_n(0.1, 960));
        }
        assert_eq!(cola.largo(), 1920);
        assert!(cola.tiradas > 0 && cola.tiradas.is_multiple_of(2));
        // Al vaciarse rellena con silencio y vuelve a esperar.
        let mut grande = vec![1.0f32; 4000];
        cola.sacar(&mut grande, 1.0);
        assert_eq!(grande[1919], 0.1);
        assert_eq!(grande[1920], 0.0);
        cola.meter(std::iter::repeat_n(0.3, 100));
        cola.sacar(&mut salida, 1.0);
        assert!(salida.iter().all(|m| *m == 0.0));
    }

    /// Con bloques de 25 ms (lo normal en ALSA) la cola se estira: ni tira ni se corta, aunque
    /// lleguen dos bloques seguidos antes de que salga uno.
    #[test]
    fn la_cola_aguanta_bloques_grandes() {
        let mut cola = Cola::nueva(48_000);
        let mut salida = vec![0.0f32; 2400];
        cola.meter(std::iter::repeat_n(0.5, 2400));
        cola.sacar(&mut salida, 1.0);
        assert!(
            salida.iter().all(|m| *m == 0.5),
            "un bloque basta para empezar"
        );
        for _ in 0..50 {
            cola.meter(std::iter::repeat_n(0.5, 2400));
            cola.meter(std::iter::repeat_n(0.5, 2400));
            cola.sacar(&mut salida, 1.0);
            assert!(salida.iter().all(|m| *m == 0.5));
            cola.sacar(&mut salida, 1.0);
            assert!(salida.iter().all(|m| *m == 0.5));
        }
        assert_eq!(cola.tiradas, 0);
    }

    #[test]
    fn mono_y_multicanal_a_estereo() {
        assert_eq!(
            a_estereo(&[0.1, 0.2], 1).collect::<Vec<_>>(),
            [0.1, 0.1, 0.2, 0.2]
        );
        assert_eq!(
            a_estereo(&[0.1, 0.2, 0.3, 0.4], 2).collect::<Vec<_>>(),
            [0.1, 0.2, 0.3, 0.4]
        );
        let seis = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        assert_eq!(a_estereo(&seis, 6).collect::<Vec<_>>(), [1.0, 2.0]);
        assert_eq!(ganancia(50, false), 0.25);
        assert_eq!(ganancia(250, false), 1.0);
        assert_eq!(ganancia(80, true), 0.0);
    }

    #[test]
    fn elige_la_entrada_de_la_tarjeta() {
        let nombres: Vec<String> = [
            "default",
            "pipewire",
            "hw:CARD=PCH,DEV=0",
            "hw:CARD=MS2130,DEV=0",
            "plughw:CARD=MS2130,DEV=0",
            "sysdefault:CARD=MS2130",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        assert_eq!(
            elegir_entrada(&nombres, "MS2130").unwrap(),
            "plughw:CARD=MS2130,DEV=0"
        );
        assert_eq!(
            elegir_entrada(&nombres, "pch").unwrap(),
            "hw:CARD=PCH,DEV=0"
        );
        assert_eq!(elegir_entrada(&nombres, "pipewire").unwrap(), "pipewire");
        assert_eq!(elegir_entrada(&nombres, "Loopback"), None);
    }

    /// La tarjeta de sonido se encuentra por el mismo aparato USB que el video.
    #[test]
    fn tarjeta_por_el_mismo_usb() {
        let raiz = std::env::temp_dir().join(format!("axolot-captura-sys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raiz);
        let aparato = raiz.join("sys/devices/usb1/1-2");
        std::fs::create_dir_all(aparato.join("1-2:1.0/video4linux/video3")).unwrap();
        std::fs::create_dir_all(aparato.join("1-2:1.2/sound/card2")).unwrap();
        std::fs::create_dir_all(raiz.join("sys/class/video4linux/video3")).unwrap();
        std::os::unix::fs::symlink(
            aparato.join("1-2:1.0"),
            raiz.join("sys/class/video4linux/video3/device"),
        )
        .unwrap();
        std::fs::create_dir_all(raiz.join("asound/card2")).unwrap();
        std::fs::write(raiz.join("asound/card2/id"), "MS2130\n").unwrap();
        let id = tarjeta_de(
            Path::new("/dev/video3"),
            &raiz.join("sys"),
            &raiz.join("asound"),
        );
        assert_eq!(id.as_deref(), Some("MS2130"));
        // Una cámara sin tarjeta de sonido en su aparato.
        assert_eq!(
            tarjeta_de(
                Path::new("/dev/video9"),
                &raiz.join("sys"),
                &raiz.join("asound")
            ),
            None
        );
        let _ = std::fs::remove_dir_all(&raiz);
    }
}
