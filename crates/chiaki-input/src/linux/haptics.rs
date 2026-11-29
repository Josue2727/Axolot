// SPDX-License-Identifier: AGPL-3.0-only
// Extra: Axolot en Linux.
//! Vibración HD del DualSense en Linux, con el audio de SDL3 (como chiaki-ng).
//!
//! El DualSense se presenta como una tarjeta de sonido de 4 canales: los dos primeros son el
//! altavoz y los auriculares, y los dos últimos mueven los actuadores de la vibración HD. La PS5
//! manda la vibración como audio estéreo de 3000 Hz en bloques de 10 ms; aquí se pone en los
//! canales 3 y 4 (con silencio en el 1 y el 2) y se le entrega a SDL, que lo pasa a la frecuencia
//! del dispositivo y lo saca por PipeWire, PulseAudio o ALSA.
//!
//! Es el mismo camino que `StreamSession::InitHaptics` / `PushHapticsFrame` de chiaki-ng. Si no
//! hay SDL3 o no hay un dispositivo de audio «DualSense», [`HapticsPlayer::open`] falla y la
//! sesión usa la vibración clásica (rumble), como antes.
//!
//! **Sin probar con un mando de verdad.** Si el perfil de la tarjeta en PipeWire es estéreo en
//! vez de 4.0, la vibración sonaría por el altavoz del mando: hay que elegir el perfil de 4
//! canales en los ajustes de sonido.

use std::ffi::{c_char, c_int, c_void, CStr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::NativeError;

/// 10 ms @ 3000 Hz Stereo S16 = 120 Byte (igual que en Windows).
pub const HAPTICS_FRAME_BYTES: usize = 120;

/// Parte del nombre del dispositivo de audio del mando en Linux (chiaki-ng usa la misma).
const NOMBRE_DUALSENSE: &str = "DualSense";

const SDL_INIT_AUDIO: u32 = 0x0000_0010;
/// `SDL_AUDIO_S16LE`.
const SDL_AUDIO_S16LE: u32 = 0x8010;
/// Frecuencia y canales de lo que se le entrega a SDL (él lo convierte al formato del mando).
const FRECUENCIA: c_int = 3000;
const CANALES: c_int = 4;

#[cfg(target_os = "macos")]
const NOMBRE_SDL: &str = "libSDL3.0.dylib";
#[cfg(not(target_os = "macos"))]
const NOMBRE_SDL: &str = "libSDL3.so.0";

/// `SDL_AudioSpec`.
#[repr(C)]
struct AudioSpec {
    format: u32,
    channels: c_int,
    freq: c_int,
}

/// Las funciones de audio de SDL3 que hacen falta.
struct Api {
    _dll: libloading::Library,
    set_hint: unsafe extern "C" fn(*const c_char, *const c_char) -> bool,
    init_sub_system: unsafe extern "C" fn(u32) -> bool,
    quit_sub_system: unsafe extern "C" fn(u32),
    get_error: unsafe extern "C" fn() -> *const c_char,
    get_playback_devices: unsafe extern "C" fn(*mut c_int) -> *mut u32,
    get_device_name: unsafe extern "C" fn(u32) -> *const c_char,
    open_device_stream:
        unsafe extern "C" fn(u32, *const AudioSpec, *const c_void, *mut c_void) -> *mut c_void,
    resume_stream_device: unsafe extern "C" fn(*mut c_void) -> bool,
    put_stream_data: unsafe extern "C" fn(*mut c_void, *const c_void, c_int) -> bool,
    get_stream_queued: unsafe extern "C" fn(*mut c_void) -> c_int,
    clear_stream: unsafe extern "C" fn(*mut c_void) -> bool,
    destroy_stream: unsafe extern "C" fn(*mut c_void),
    free: unsafe extern "C" fn(*mut c_void),
}

impl Api {
    /// Carga SDL3 de `CHIAKI_SDL3`, de junto al ejecutable, de la carpeta del paquete o del
    /// sistema (el mismo orden que los mandos en `sdl.rs`).
    fn cargar() -> Result<Self, String> {
        let mut candidatos: Vec<PathBuf> = Vec::new();
        if let Some(r) = std::env::var_os("CHIAKI_SDL3") {
            candidatos.push(PathBuf::from(r));
        } else {
            if let Some(dir) = std::env::current_exe()
                .ok()
                .and_then(|e| e.parent().map(PathBuf::from))
            {
                candidatos.push(dir.join(NOMBRE_SDL));
                candidatos.push(dir.join("..").join("lib").join("axolot").join(NOMBRE_SDL));
            }
            candidatos.push(PathBuf::from(NOMBRE_SDL));
        }
        let mut ultimo = String::from("SDL3 not found");
        for ruta in candidatos {
            // SAFETY: SDL3 es una biblioteca conocida; cargarla no ejecuta nada nuestro.
            match unsafe { libloading::Library::new(&ruta) } {
                Ok(dll) => return Self::resolver(dll),
                Err(e) => ultimo = format!("could not load {}: {e}", ruta.display()),
            }
        }
        Err(ultimo)
    }

    fn resolver(dll: libloading::Library) -> Result<Self, String> {
        macro_rules! f {
            ($nombre:literal) => {
                // SAFETY: el tipo de cada campo es la firma de esa función en SDL3.
                *unsafe { dll.get(concat!($nombre, "\0").as_bytes()) }
                    .map_err(|e| format!("SDL3 lacks {}: {e}", $nombre))?
            };
        }
        Ok(Api {
            set_hint: f!("SDL_SetHint"),
            init_sub_system: f!("SDL_InitSubSystem"),
            quit_sub_system: f!("SDL_QuitSubSystem"),
            get_error: f!("SDL_GetError"),
            get_playback_devices: f!("SDL_GetAudioPlaybackDevices"),
            get_device_name: f!("SDL_GetAudioDeviceName"),
            open_device_stream: f!("SDL_OpenAudioDeviceStream"),
            resume_stream_device: f!("SDL_ResumeAudioStreamDevice"),
            put_stream_data: f!("SDL_PutAudioStreamData"),
            get_stream_queued: f!("SDL_GetAudioStreamQueued"),
            clear_stream: f!("SDL_ClearAudioStream"),
            destroy_stream: f!("SDL_DestroyAudioStream"),
            free: f!("SDL_free"),
            _dll: dll,
        })
    }

    fn error(&self) -> String {
        // SAFETY: SDL_GetError devuelve siempre una cadena válida terminada en 0.
        unsafe { CStr::from_ptr((self.get_error)()) }
            .to_string_lossy()
            .into_owned()
    }

    /// Los dispositivos de salida de audio: (id, nombre).
    fn salidas(&self) -> Vec<(u32, String)> {
        let mut n: c_int = 0;
        // SAFETY: SDL entrega una lista de `n` ids que se libera con SDL_free; los nombres son
        // cadenas de SDL válidas hasta la siguiente llamada, y se copian enseguida.
        unsafe {
            let ids = (self.get_playback_devices)(&mut n);
            if ids.is_null() {
                return Vec::new();
            }
            let lista = std::slice::from_raw_parts(ids, usize::try_from(n).unwrap_or(0))
                .iter()
                .map(|&id| {
                    let p = (self.get_device_name)(id);
                    let nombre = if p.is_null() {
                        String::new()
                    } else {
                        CStr::from_ptr(p).to_string_lossy().into_owned()
                    };
                    (id, nombre)
                })
                .collect();
            (self.free)(ids.cast());
            lista
        }
    }
}

/// El flujo de audio abierto en SDL. Sus funciones se pueden llamar desde cualquier hilo.
struct Flujo(*mut c_void);
// SAFETY: SDL_AudioStream lleva su propio candado; SDL documenta que poner datos y destruirlo
// es seguro desde cualquier hilo.
unsafe impl Send for Flujo {}
unsafe impl Sync for Flujo {}

/// Salida de vibración HD por el dispositivo de audio del DualSense.
pub struct HapticsPlayer {
    api: Api,
    flujo: Flujo,
    device_name: String,
    frames_pushed: AtomicUsize,
    /// Extra: veces que se vació la cola por pasar de 60 ms.
    vaciados: AtomicUsize,
}

impl HapticsPlayer {
    /// Busca el dispositivo de audio del DualSense y abre un flujo de 4 canales hacia él.
    pub fn open() -> Result<Self, NativeError> {
        let api = Api::cargar().map_err(NativeError::Audio)?;
        // SAFETY: llamadas de SDL con argumentos válidos; cada fallo se comprueba.
        unsafe {
            // Que SDL no se quede con SIGINT/SIGTERM (ver sdl.rs).
            (api.set_hint)(c"SDL_NO_SIGNAL_HANDLERS".as_ptr(), c"1".as_ptr());
            if !(api.init_sub_system)(SDL_INIT_AUDIO) {
                return Err(NativeError::Audio(format!(
                    "SDL audio init failed: {}",
                    api.error()
                )));
            }
        }
        let salidas = api.salidas();
        let Some((id, device_name)) = elegir(&salidas) else {
            // SAFETY: empareja el SDL_InitSubSystem de arriba.
            unsafe { (api.quit_sub_system)(SDL_INIT_AUDIO) };
            return Err(NativeError::Audio(format!(
                "No audio device matching '{NOMBRE_DUALSENSE}' found"
            )));
        };
        let spec = AudioSpec {
            format: SDL_AUDIO_S16LE,
            channels: CANALES,
            freq: FRECUENCIA,
        };
        // SAFETY: `spec` vive durante la llamada; sin callback, los datos se ponen a mano.
        let flujo =
            unsafe { (api.open_device_stream)(id, &spec, std::ptr::null(), std::ptr::null_mut()) };
        if flujo.is_null() {
            let error = api.error();
            // SAFETY: empareja el SDL_InitSubSystem de arriba.
            unsafe { (api.quit_sub_system)(SDL_INIT_AUDIO) };
            return Err(NativeError::Audio(format!(
                "Could not open '{device_name}': {error}"
            )));
        }
        // SAFETY: `flujo` es válido; el dispositivo nace en pausa y hay que reanudarlo.
        if !unsafe { (api.resume_stream_device)(flujo) } {
            tracing::warn!("Haptics output did not resume: {}", api.error());
        }
        tracing::info!("Haptics output opened: {device_name}");
        Ok(HapticsPlayer {
            api,
            flujo: Flujo(flujo),
            device_name,
            frames_pushed: AtomicUsize::new(0),
            vaciados: AtomicUsize::new(0),
        })
    }

    pub fn device_name(&self) -> &str {
        &self.device_name
    }

    /// Un bloque de 10 ms (estéreo S16 a 3000 Hz) a la cola de audio del mando.
    pub fn push_haptics_frame(&self, buf: &[u8]) -> Result<(), NativeError> {
        if buf.is_empty() {
            tracing::warn!("Received empty haptics frame");
            return Ok(());
        }
        let datos = a_cuatro_canales(buf).ok_or_else(|| {
            NativeError::Audio(format!("Haptics audio has invalid size: {}", buf.len()))
        })?;
        let largo = c_int::try_from(datos.len())
            .map_err(|_| NativeError::Audio("Haptics frame too large".into()))?;
        // Extra: como chiaki-ng 1.10.1, con más de 60 ms esperando se vacía la cola: tras un corte
        // de red los hápticos llegan juntos y, sin esto, quedaban atrasados el resto de la sesión.
        // SAFETY: `flujo` es válido mientras exista el reproductor.
        if sobra_cola(unsafe { (self.api.get_stream_queued)(self.flujo.0) }) {
            // SAFETY: igual que arriba.
            unsafe { (self.api.clear_stream)(self.flujo.0) };
            self.vaciados.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: `flujo` es válido mientras exista el reproductor y `datos` mide `largo` bytes.
        if !unsafe { (self.api.put_stream_data)(self.flujo.0, datos.as_ptr().cast(), largo) } {
            return Err(NativeError::Audio(format!(
                "Could not queue haptics audio: {}",
                self.api.error()
            )));
        }
        self.frames_pushed.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    pub fn frames_pushed(&self) -> usize {
        self.frames_pushed.load(Ordering::Relaxed)
    }

    /// Extra: veces que se tiró lo que esperaba por pasar de 60 ms.
    pub fn atrasos_tirados(&self) -> usize {
        self.vaciados.load(Ordering::Relaxed)
    }

    /// Cierra la salida.
    pub fn close(self) {}
}

impl Drop for HapticsPlayer {
    fn drop(&mut self) {
        // SAFETY: el flujo se destruye una sola vez (cierra también el dispositivo) y se
        // empareja el SDL_InitSubSystem de `open`.
        unsafe {
            (self.api.destroy_stream)(self.flujo.0);
            (self.api.quit_sub_system)(SDL_INIT_AUDIO);
        }
    }
}

impl std::fmt::Debug for HapticsPlayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HapticsPlayer")
            .field("device_name", &self.device_name)
            .finish()
    }
}

/// El dispositivo de audio del DualSense entre las salidas (id, nombre).
fn elegir(salidas: &[(u32, String)]) -> Option<(u32, String)> {
    salidas
        .iter()
        .find(|(_, nombre)| nombre.contains(NOMBRE_DUALSENSE))
        .cloned()
}

/// Estéreo S16 → 4 canales S16: silencio en el 1 y el 2 (altavoz y auriculares) y la vibración
/// en el 3 y el 4 (los actuadores). `None` si el bloque no son muestras estéreo completas.
/// Extra: lo más que se deja esperar en la cola del mando (60 ms, como chiaki-ng 1.10.1), en
/// bytes de entrada: 4 canales S16 a 3000 Hz.
const COLA_MAX: c_int = FRECUENCIA * CANALES * 2 * 60 / 1000;

/// Extra: ¿hay más de 60 ms esperando? (un error de SDL, -1, no vacía nada).
fn sobra_cola(en_cola: c_int) -> bool {
    en_cola > COLA_MAX
}

fn a_cuatro_canales(estereo: &[u8]) -> Option<Vec<u8>> {
    const MUESTRA_ESTEREO: usize = 2 * std::mem::size_of::<i16>();
    if !estereo.len().is_multiple_of(MUESTRA_ESTEREO) {
        return None;
    }
    let mut salida = Vec::with_capacity(estereo.len() * 2);
    for muestra in estereo.as_chunks::<MUESTRA_ESTEREO>().0 {
        salida.extend_from_slice(&[0u8; MUESTRA_ESTEREO]);
        salida.extend_from_slice(muestra);
    }
    Some(salida)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Extra: 60 ms son 6 bloques de 10 ms (240 bytes cada uno en 4 canales a 3000 Hz).
    #[test]
    fn la_cola_se_vacia_con_mas_de_60_ms() {
        let bloque = a_cuatro_canales(&[0u8; 120]).unwrap().len() as c_int;
        assert_eq!(bloque, 240);
        assert!(!sobra_cola(6 * bloque));
        assert!(sobra_cola(6 * bloque + 1));
        assert!(!sobra_cola(-1), "un error de SDL no vacía nada");
    }

    #[test]
    fn la_vibracion_va_a_los_canales_3_y_4() {
        // Dos muestras estéreo: (1, 2) y (-3, 4).
        let mut estereo = Vec::new();
        for v in [1i16, 2, -3, 4] {
            estereo.extend_from_slice(&v.to_le_bytes());
        }
        let cuatro = a_cuatro_canales(&estereo).unwrap();
        let muestras: Vec<i16> = cuatro
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]))
            .collect();
        assert_eq!(muestras, [0, 0, 1, 2, 0, 0, -3, 4]);
        // Un bloque de la PS5 (10 ms) queda en 240 bytes.
        assert_eq!(
            a_cuatro_canales(&[0u8; HAPTICS_FRAME_BYTES]).unwrap().len(),
            240
        );
        // Un bloque cortado no vale.
        assert_eq!(a_cuatro_canales(&[0u8; 6]), None);
    }

    #[test]
    fn elige_el_dualsense_entre_las_salidas() {
        let salidas = vec![
            (7, "Built-in Audio Analog Stereo".to_owned()),
            (
                9,
                "DualSense Wireless Controller Analog Surround 4.0".to_owned(),
            ),
        ];
        assert_eq!(elegir(&salidas).map(|s| s.0), Some(9));
        assert_eq!(elegir(&salidas[..1]), None);
        let edge = vec![(3, "DualSense Edge Wireless Controller".to_owned())];
        assert_eq!(elegir(&edge).map(|s| s.0), Some(3));
    }

    /// Sin mando conectado (o sin SDL3) abrir falla con un mensaje, sin romper nada: la sesión
    /// sigue con la vibración clásica.
    #[test]
    fn sin_dualsense_falla_limpio() {
        match HapticsPlayer::open() {
            Ok(p) => assert!(p.device_name().contains(NOMBRE_DUALSENSE)),
            Err(e) => assert!(!e.to_string().is_empty()),
        }
    }
}
