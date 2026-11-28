// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Extra: mandos del PC leídos con SDL3, como PS-WRAP y chiaki-ng (el cliente C++ original).
//!
//! Este port había cambiado SDL por gilrs. Con SDL3 los mandos Xbox/8BitDo se leen igual que
//! en PS-WRAP: misma base de mandos, botón Guía/Home = PS, y los ejes ya vienen con el convenio
//! de la PS (Y abajo = positivo), sin conversiones propias. El mapeo de botones y gatillos es el
//! de `Controller::HandleButtonEvent`/`HandleAxisEvent` de chiaki-ng.
//!
//! `SDL3.dll` (licencia zlib) se carga al arrancar desde la carpeta de axolot.exe (o la ruta de
//! `CHIAKI_SDL3`). Si no está, o con `CHIAKI_MANDOS=gilrs`, [`crate::gamepad::GamepadManager`]
//! sigue con gilrs. Los mandos de Sony no se tocan aquí: van por HID nativo (dualsense.rs).
//!
//! SDL vive en un hilo propio (inicio, lectura y vibración en el mismo hilo) que lee los mandos
//! cada [`INTERVALO`] y manda las novedades por un canal.

use std::collections::{HashMap, HashSet};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use chiaki_core::controller::{
    ControllerState, BUTTON_BOX, BUTTON_CROSS, BUTTON_DPAD_DOWN, BUTTON_DPAD_LEFT,
    BUTTON_DPAD_RIGHT, BUTTON_DPAD_UP, BUTTON_L1, BUTTON_L3, BUTTON_MOON, BUTTON_OPTIONS,
    BUTTON_PS, BUTTON_PYRAMID, BUTTON_R1, BUTTON_R3, BUTTON_SHARE, BUTTON_TOUCHPAD,
};

use crate::gamepad::GamepadDeviceInfo;

/// Cada cuánto se leen los mandos (`UPDATE_INTERVAL_MS` de chiaki-ng).
pub const INTERVALO: Duration = Duration::from_millis(4);
/// Cada cuánto se buscan mandos nuevos.
const BUSQUEDA: Duration = Duration::from_millis(500);
/// Extra: cada cuánto se pregunta la batería de cada mando.
const BATERIA_CADA: Duration = Duration::from_secs(30);

const SDL_INIT_GAMEPAD: u32 = 0x0000_2000;

#[cfg(windows)]
const NOMBRE_DLL: &str = "SDL3.dll";
#[cfg(target_os = "macos")]
const NOMBRE_DLL: &str = "libSDL3.0.dylib";
#[cfg(all(unix, not(target_os = "macos")))]
const NOMBRE_DLL: &str = "libSDL3.so.0";

/// `SDL_GamepadButton` → botón de la PS (como `Controller::HandleButtonEvent`).
const BOTONES: [(c_int, u32); 16] = [
    (0, BUTTON_CROSS),       // SOUTH (A)
    (1, BUTTON_MOON),        // EAST (B)
    (2, BUTTON_BOX),         // WEST (X)
    (3, BUTTON_PYRAMID),     // NORTH (Y)
    (4, BUTTON_SHARE),       // BACK (Select/View)
    (5, BUTTON_PS),          // GUIDE (Home/Xbox)
    (6, BUTTON_OPTIONS),     // START
    (7, BUTTON_L3),          // LEFT_STICK
    (8, BUTTON_R3),          // RIGHT_STICK
    (9, BUTTON_L1),          // LEFT_SHOULDER
    (10, BUTTON_R1),         // RIGHT_SHOULDER
    (11, BUTTON_DPAD_UP),    // DPAD_UP
    (12, BUTTON_DPAD_DOWN),  // DPAD_DOWN
    (13, BUTTON_DPAD_LEFT),  // DPAD_LEFT
    (14, BUTTON_DPAD_RIGHT), // DPAD_RIGHT
    (20, BUTTON_TOUCHPAD),   // TOUCHPAD
];

// `SDL_GamepadAxis`.
const EJE_IZQ_X: c_int = 0;
const EJE_IZQ_Y: c_int = 1;
const EJE_DER_X: c_int = 2;
const EJE_DER_Y: c_int = 3;
const EJE_L2: c_int = 4;
const EJE_R2: c_int = 5;

/// Gatillo de SDL (0..32767) → 0..255, como chiaki-ng (`value >> 7`).
pub fn gatillo(valor: i16) -> u8 {
    (valor.max(0) >> 7) as u8
}

/// Grados junto a cada dirección recta (arriba, abajo, izquierda, derecha) en los que la
/// palanca se endereza: con el ajuste `plus/enderezar` (por defecto no: las palancas van tal
/// cual, como PS-WRAP y chiaki-ng).
pub const RECTO_GRADOS: u8 = 15;
static RECTO: AtomicU8 = AtomicU8::new(0);

/// Enciende/apaga el enderezado de palancas (vale en caliente).
pub fn set_enderezar(activo: bool) {
    RECTO.store(if activo { RECTO_GRADOS } else { 0 }, Ordering::Relaxed);
}

/// Grados de enderezado en uso (0 = palancas tal cual).
pub fn enderezado() -> u8 {
    RECTO.load(Ordering::Relaxed)
}

/// Endereza la palanca cerca de arriba/abajo/izquierda/derecha. Hay mandos que al empujar
/// «recto» marcan un buen trozo de lado (el 8BitDo Ultimate 2 medido en Windows: arriba del
/// todo con un 25 % a la derecha, unos 14°) y en el juego el personaje se va abriendo o la
/// cámara gira sola. Es continuo (sin saltos): los primeros `grados` junto a cada eje van al
/// eje y el resto hasta la diagonal se reparte, así que las diagonales siguen exactas. Con
/// poca inclinación (apuntar fino) no cambia nada; entra poco a poco entre el 20 % y el 40 %
/// del recorrido. Ojo: dentro de esos grados no hay término medio (al caminar no se puede ir
/// un poco de lado) y el rumbo cambia al empujar más, así que solo vale para palancas muy
/// torcidas y va apagado por defecto.
pub fn enderezar(x: i16, y: i16, grados: f32) -> (i16, i16) {
    const MAX: f32 = 32767.0;
    if grados <= 0.0 {
        return (x, y);
    }
    let (fx, fy) = (f32::from(x), f32::from(y));
    let fuerza = fx.hypot(fy);
    let mezcla = ((fuerza / MAX - 0.2) / 0.2).clamp(0.0, 1.0);
    if mezcla == 0.0 {
        return (x, y);
    }
    let zona = grados.min(40.0).to_radians() * mezcla;
    let (mayor, menor) = (fx.abs().max(fy.abs()), fx.abs().min(fy.abs()));
    let angulo = menor.atan2(mayor); // 0..45°
    let cuarto = std::f32::consts::FRAC_PI_4;
    let nuevo = if angulo <= zona {
        0.0
    } else {
        (angulo - zona) / (cuarto - zona) * cuarto
    };
    let fuerza = fuerza.min(MAX);
    let (m, n) = (fuerza * nuevo.cos(), fuerza * nuevo.sin());
    let (nx, ny) = if fx.abs() >= fy.abs() { (m, n) } else { (n, m) };
    let con_signo = |v: f32, original: f32| (v.round() * original.signum()) as i16;
    (con_signo(nx, fx), con_signo(ny, fy))
}

/// Aplica el enderezado en uso a las dos palancas.
fn enderezado_de(mut s: ControllerState) -> ControllerState {
    let g = f32::from(enderezado());
    if g > 0.0 {
        (s.left_x, s.left_y) = enderezar(s.left_x, s.left_y, g);
        (s.right_x, s.right_y) = enderezar(s.right_x, s.right_y, g);
    }
    s
}

/// Dirección recta más cercana y cuánto se tuerce (grados) con la palanca casi a fondo.
/// Direcciones: 0 arriba, 1 abajo, 2 izquierda, 3 derecha. Signo: hacia la derecha en
/// arriba/abajo, hacia abajo en izquierda/derecha. `None` si no va a fondo o va en diagonal.
fn inclinacion(x: i16, y: i16) -> Option<(usize, f32)> {
    let (fx, fy) = (f32::from(x), f32::from(y));
    if fx.hypot(fy) < 0.85 * 32767.0 {
        return None;
    }
    let (dir, grados) = if fy.abs() >= fx.abs() {
        (
            if fy < 0.0 { 0 } else { 1 },
            fx.atan2(fy.abs()).to_degrees(),
        )
    } else {
        (
            if fx < 0.0 { 2 } else { 3 },
            fy.atan2(fx.abs()).to_degrees(),
        )
    };
    (grados.abs() <= 25.0).then_some((dir, grados))
}

/// Lo que se tuerce cada palanca al empujarla recta, para el log (antes de enderezar).
#[derive(Debug, Default)]
struct Desvio {
    /// `[palanca][dirección]`: suma de grados y lecturas (una cada [`INTERVALO`]).
    suma: [[f32; 4]; 2],
    n: [[u32; 4]; 2],
}

/// Lecturas mínimas para contar una dirección (medio segundo empujando).
const DESVIO_MUESTRAS: u32 = 125;
/// Desvío por debajo del cual la palanca cuenta como recta.
const DESVIO_MINIMO: f32 = 3.0;
/// Cada cuánto se resume en el log.
const DESVIO_CADA: Duration = Duration::from_secs(60);

impl Desvio {
    fn anotar(&mut self, s: &ControllerState) {
        for (p, (x, y)) in [(s.left_x, s.left_y), (s.right_x, s.right_y)]
            .into_iter()
            .enumerate()
        {
            if let Some((d, g)) = inclinacion(x, y) {
                self.suma[p][d] += g;
                self.n[p][d] += 1;
            }
        }
    }

    /// «palanca izquierda arriba: 12° hacia la derecha · …» con lo que se tuerce de verdad;
    /// `None` si no hay bastantes lecturas o va recta. Vacía lo anotado.
    fn resumen(&mut self) -> Option<String> {
        const PALANCA: [&str; 2] = ["left", "right"];
        const DIR: [&str; 4] = ["up", "down", "left", "right"];
        let mut partes = Vec::new();
        for p in 0..2 {
            for d in 0..4 {
                if self.n[p][d] < DESVIO_MUESTRAS {
                    continue;
                }
                let g = self.suma[p][d] / self.n[p][d] as f32;
                if g.abs() < DESVIO_MINIMO {
                    continue;
                }
                let hacia = match (d < 2, g > 0.0) {
                    (true, true) => "to the right",
                    (true, false) => "to the left",
                    (false, true) => "down",
                    (false, false) => "up",
                };
                partes.push(format!(
                    "{} stick {}: {:.0}° {hacia}",
                    PALANCA[p],
                    DIR[d],
                    g.abs()
                ));
            }
        }
        *self = Desvio::default();
        (!partes.is_empty()).then(|| partes.join(" · "))
    }
}

/// Estado para la PS a partir de los botones y ejes de SDL. Los sticks pasan tal cual: SDL y
/// la PS usan el mismo convenio (Y abajo = positivo).
pub fn estado_desde(boton: impl Fn(c_int) -> bool, eje: impl Fn(c_int) -> i16) -> ControllerState {
    estado_con_caras(boton, eje, &CARAS_POSICION)
}

/// Extra: botones de la PS de SOUTH, EAST, WEST y NORTH por su posición (abajo = ✕), que es lo
/// que da SDL3 siempre.
pub const CARAS_POSICION: [u32; 4] = [BUTTON_CROSS, BUTTON_MOON, BUTTON_BOX, BUTTON_PYRAMID];

static POR_POSICION: AtomicBool = AtomicBool::new(false);

/// Extra: «Botones por posición» (Ajustes › Control). Apagado, los botones de la cara van por lo
/// que dice cada uno (en un mando de Nintendo, A = ✕ aunque esté a la derecha); encendido, por
/// dónde están (abajo = ✕). Solo cambia algo en mandos cuyas letras no siguen el orden de Xbox.
/// Vale en caliente.
pub fn set_botones_por_posicion(activo: bool) {
    POR_POSICION.store(activo, Ordering::Relaxed);
}

pub fn botones_por_posicion() -> bool {
    POR_POSICION.load(Ordering::Relaxed)
}

/// `SDL_GamepadButtonLabel` → botón de la PS que dice esa letra o símbolo.
fn cara_de_etiqueta(etiqueta: c_int) -> Option<u32> {
    match etiqueta {
        1 | 5 => Some(BUTTON_CROSS),   // A, CROSS
        2 | 6 => Some(BUTTON_MOON),    // B, CIRCLE
        3 | 7 => Some(BUTTON_BOX),     // X, SQUARE
        4 | 8 => Some(BUTTON_PYRAMID), // Y, TRIANGLE
        _ => None,
    }
}

/// Extra: botones de la PS de SOUTH, EAST, WEST y NORTH según sus etiquetas (las de
/// `SDL_GetGamepadButtonLabel`). `None` si falta alguna o no son las cuatro distintas.
pub fn caras_por_etiqueta(etiquetas: [c_int; 4]) -> Option<[u32; 4]> {
    let c = etiquetas.map(cara_de_etiqueta);
    let caras = [c[0]?, c[1]?, c[2]?, c[3]?];
    (caras.iter().fold(0, |a, b| a | b) == CARAS_POSICION.iter().fold(0, |a, b| a | b))
        .then_some(caras)
}

/// Como [`estado_desde`] con los botones de la cara dados (ver [`caras_por_etiqueta`]).
pub fn estado_con_caras(
    boton: impl Fn(c_int) -> bool,
    eje: impl Fn(c_int) -> i16,
    caras: &[u32; 4],
) -> ControllerState {
    let mut s = ControllerState::default();
    for (b, mascara) in BOTONES {
        let mascara = usize::try_from(b)
            .ok()
            .and_then(|i| caras.get(i).copied())
            .unwrap_or(mascara);
        if boton(b) {
            s.buttons |= mascara;
        }
    }
    s.left_x = eje(EJE_IZQ_X);
    s.left_y = eje(EJE_IZQ_Y);
    s.right_x = eje(EJE_DER_X);
    s.right_y = eje(EJE_DER_Y);
    s.l2_state = gatillo(eje(EJE_L2));
    s.r2_state = gatillo(eje(EJE_R2));
    s
}

/// Nombre para mostrar. El controlador XInput de SDL solo dice «XInput Controller #n».
pub fn nombre_visible(vid: u16, pid: u16, nombre: String) -> String {
    if !nombre.starts_with("XInput Controller") {
        return nombre;
    }
    match (vid, pid) {
        (0x2dc8, 0x310b) => "8BitDo Ultimate 2".into(),
        (0x2dc8, _) => "Mando 8BitDo".into(),
        (0x045e, _) => "Mando Xbox".into(),
        _ => nombre,
    }
}

/// Lo que el hilo de SDL cuenta al [`GamepadManager`](crate::gamepad::GamepadManager).
#[derive(Debug, Clone)]
pub enum Novedad {
    Conectado {
        id: u32,
        info: GamepadDeviceInfo,
        estado: ControllerState,
    },
    Desconectado(u32),
    Estado {
        id: u32,
        estado: ControllerState,
    },
}

struct Vibrar {
    id: u32,
    izquierdo: u16,
    derecho: u16,
    ms: u32,
}

/// `SDL_GUID`: 16 bytes que SDL pasa por valor.
#[repr(C)]
#[derive(Clone, Copy)]
struct Guid {
    data: [u8; 16],
}

/// Funciones de SDL3 que usamos (ABI C; `bool` de C99 = `bool` de Rust).
struct Api {
    set_hint: unsafe extern "C" fn(*const c_char, *const c_char) -> bool,
    init: unsafe extern "C" fn(u32) -> bool,
    quit: unsafe extern "C" fn(),
    version: unsafe extern "C" fn() -> c_int,
    error: unsafe extern "C" fn() -> *const c_char,
    lista: unsafe extern "C" fn(*mut c_int) -> *mut u32,
    liberar: unsafe extern "C" fn(*mut c_void),
    abrir: unsafe extern "C" fn(u32) -> *mut c_void,
    cerrar: unsafe extern "C" fn(*mut c_void),
    conectado: unsafe extern "C" fn(*mut c_void) -> bool,
    nombre: unsafe extern "C" fn(*mut c_void) -> *const c_char,
    fabricante: unsafe extern "C" fn(*mut c_void) -> u16,
    producto: unsafe extern "C" fn(*mut c_void) -> u16,
    eje: unsafe extern "C" fn(*mut c_void, c_int) -> i16,
    boton: unsafe extern "C" fn(*mut c_void, c_int) -> bool,
    vibrar: unsafe extern "C" fn(*mut c_void, u16, u16, u32) -> bool,
    // Extra: batería (SDL 3.2+; si la DLL no la tiene, sin batería).
    bateria: Option<unsafe extern "C" fn(*mut c_void, *mut c_int) -> c_int>,
    // Extra: letra o símbolo de cada botón (`SDL_GetGamepadButtonLabel`, SDL 3.2+), para
    // «Botones por posición». Sin ella, siempre por posición.
    etiqueta: Option<unsafe extern "C" fn(*mut c_void, c_int) -> c_int>,
    actualizar: unsafe extern "C" fn(),
    eventos_mando: unsafe extern "C" fn(bool),
    eventos_joystick: unsafe extern "C" fn(bool),
    sacar_evento: unsafe extern "C" fn(*mut c_void) -> bool,
    // Extra: para reconocer el mando virtual de Steam Input (ver `crate::steam`).
    guid_de_id: unsafe extern "C" fn(u32) -> Guid,
    info_guid: unsafe extern "C" fn(Guid, *mut u16, *mut u16, *mut u16, *mut u16),
    handle_steam: unsafe extern "C" fn(*mut c_void) -> u64,
    // Al final: se descarga después de soltar todo lo anterior.
    _dll: libloading::Library,
}

impl Api {
    /// # Safety
    /// `ruta` debe ser una SDL3 de verdad: los tipos de arriba son los de su ABI.
    unsafe fn cargar(ruta: &Path) -> Result<Self, String> {
        let dll = libloading::Library::new(ruta)
            .map_err(|e| format!("could not load {}: {e}", ruta.display()))?;
        macro_rules! f {
            ($nombre:literal) => {
                *dll.get(concat!($nombre, "\0").as_bytes())
                    .map_err(|e| format!("{} lacks {}: {e}", ruta.display(), $nombre))?
            };
        }
        Ok(Self {
            set_hint: f!("SDL_SetHint"),
            init: f!("SDL_Init"),
            quit: f!("SDL_Quit"),
            version: f!("SDL_GetVersion"),
            error: f!("SDL_GetError"),
            lista: f!("SDL_GetGamepads"),
            liberar: f!("SDL_free"),
            abrir: f!("SDL_OpenGamepad"),
            cerrar: f!("SDL_CloseGamepad"),
            conectado: f!("SDL_GamepadConnected"),
            nombre: f!("SDL_GetGamepadName"),
            fabricante: f!("SDL_GetGamepadVendor"),
            producto: f!("SDL_GetGamepadProduct"),
            eje: f!("SDL_GetGamepadAxis"),
            boton: f!("SDL_GetGamepadButton"),
            vibrar: f!("SDL_RumbleGamepad"),
            bateria: dll
                .get::<unsafe extern "C" fn(*mut c_void, *mut c_int) -> c_int>(
                    b"SDL_GetGamepadPowerInfo\0",
                )
                .ok()
                .map(|f| *f),
            etiqueta: dll
                .get::<unsafe extern "C" fn(*mut c_void, c_int) -> c_int>(
                    b"SDL_GetGamepadButtonLabel\0",
                )
                .ok()
                .map(|f| *f),
            actualizar: f!("SDL_UpdateGamepads"),
            eventos_mando: f!("SDL_SetGamepadEventsEnabled"),
            eventos_joystick: f!("SDL_SetJoystickEventsEnabled"),
            sacar_evento: f!("SDL_PollEvent"),
            guid_de_id: f!("SDL_GetGamepadGUIDForID"),
            info_guid: f!("SDL_GetJoystickGUIDInfo"),
            handle_steam: f!("SDL_GetGamepadSteamHandle"),
            _dll: dll,
        })
    }

    fn texto(p: *const c_char) -> String {
        if p.is_null() {
            return String::new();
        }
        // SAFETY: SDL devuelve cadenas UTF-8 terminadas en 0 que viven mientras haga falta.
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }

    /// ¿Es el mando virtual de Steam Input? Cuando Steam ya escribió su lista de mandos, SDL
    /// devuelve el fabricante del mando real, así que se mira el GUID crudo y el handle.
    fn virtual_de_steam(&self, id: u32, gp: *mut c_void) -> bool {
        let (mut vid, mut pid, mut version, mut crc) = (0u16, 0u16, 0u16, 0u16);
        // SAFETY: `id` recién listado por SDL, `gp` abierto, y punteros a variables locales.
        let handle = unsafe {
            let guid = (self.guid_de_id)(id);
            (self.info_guid)(guid, &mut vid, &mut pid, &mut version, &mut crc);
            (self.handle_steam)(gp)
        };
        crate::steam::es_virtual(vid, pid) || handle != 0
    }

    fn pista(&self, nombre: &str, valor: &str) {
        let (Ok(n), Ok(v)) = (CString::new(nombre), CString::new(valor)) else {
            return;
        };
        // SAFETY: cadenas válidas terminadas en 0; SDL las copia.
        unsafe { (self.set_hint)(n.as_ptr(), v.as_ptr()) };
    }

    /// Arranca SDL solo con mandos. Devuelve la versión ("3.4.0").
    fn iniciar(&self) -> Result<String, String> {
        // Leer el mando aunque la ventana no esté delante (chiaki-ng hace lo mismo).
        self.pista("SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", "1");
        // XInput directo en vez de Raw Input: no necesita ventana ni cola de mensajes y da
        // los mismos valores para mandos Xbox/8BitDo.
        self.pista("SDL_JOYSTICK_RAWINPUT", "0");
        // Los mandos de Sony los maneja dualsense.rs por HID: que SDL no les mande informes.
        self.pista("SDL_JOYSTICK_HIDAPI_PS4", "0");
        self.pista("SDL_JOYSTICK_HIDAPI_PS5", "0");
        // Linux: SDL_Init se queda con SIGINT y SIGTERM (los vuelve un evento de salida que aquí
        // nadie lee) y la app ya no se cierra con `kill` ni al cerrar la sesión. Que no los toque.
        self.pista("SDL_NO_SIGNAL_HANDLERS", "1");
        // Extra: abierto desde Steam con Steam Input, los mandos llegan como el mando virtual
        // de Steam, que SDL descarta si no se le permite (Steam suele avisarlo con la misma
        // variable; así no dependemos de ello).
        crate::steam::registrar_entorno();
        if crate::steam::bajo_steam() {
            self.pista("SDL_GAMECONTROLLER_ALLOW_STEAM_VIRTUAL_GAMEPAD", "1");
        }
        // SAFETY: llamadas sin argumentos peligrosos, en el hilo que usará SDL.
        unsafe {
            if !(self.init)(SDL_INIT_GAMEPAD) {
                return Err(format!("SDL_Init failed: {}", Self::texto((self.error)())));
            }
            // Sin cola de eventos: leemos el estado nosotros (SDL_UpdateGamepads).
            (self.eventos_mando)(false);
            (self.eventos_joystick)(false);
            let v = (self.version)();
            Ok(format!(
                "{}.{}.{}",
                v / 1_000_000,
                v / 1000 % 1000,
                v % 1000
            ))
        }
    }

    fn ids(&self) -> Vec<u32> {
        let mut n: c_int = 0;
        // SAFETY: SDL devuelve un arreglo de `n` ids que hay que liberar con SDL_free.
        unsafe {
            let p = (self.lista)(&mut n);
            if p.is_null() {
                return Vec::new();
            }
            let ids = std::slice::from_raw_parts(p, n.max(0) as usize).to_vec();
            (self.liberar)(p.cast());
            ids
        }
    }

    /// Lectura sin enderezar (palancas tal cual, como PS-WRAP/chiaki-ng). `etiquetas`: los
    /// botones de la cara por su letra (ver [`caras_por_etiqueta`]); se usan si «Botones por
    /// posición» está apagado.
    fn leer_crudo(&self, gp: *mut c_void, etiquetas: Option<&[u32; 4]>) -> ControllerState {
        let caras = match etiquetas {
            Some(c) if !botones_por_posicion() => c,
            _ => &CARAS_POSICION,
        };
        // SAFETY: `gp` es un mando abierto por este hilo y aún no cerrado.
        estado_con_caras(
            |b| unsafe { (self.boton)(gp, b) },
            |e| unsafe { (self.eje)(gp, e) },
            caras,
        )
    }

    /// Extra: los botones de la cara por su letra, si no coinciden con la posición.
    fn caras_de(&self, gp: *mut c_void) -> Option<[u32; 4]> {
        let f = self.etiqueta?;
        // SAFETY: `gp` abierto por este hilo; SOUTH, EAST, WEST y NORTH son 0..=3.
        let etiquetas = [0, 1, 2, 3].map(|b| unsafe { f(gp, b) });
        caras_por_etiqueta(etiquetas).filter(|c| *c != CARAS_POSICION)
    }
}

/// Mandos leídos con SDL3 en su propio hilo.
pub struct Sdl {
    novedades: Mutex<mpsc::Receiver<Novedad>>,
    ordenes: Mutex<mpsc::Sender<Vibrar>>,
    vivo: Arc<AtomicBool>,
    hilo: Mutex<Option<JoinHandle<()>>>,
    version: String,
}

impl Sdl {
    /// Dónde buscar SDL3: `CHIAKI_SDL3` o junto a axolot.exe.
    pub fn ruta_dll() -> Option<PathBuf> {
        if let Some(r) = std::env::var_os("CHIAKI_SDL3") {
            return Some(PathBuf::from(r));
        }
        let exe = std::env::current_exe().ok()?;
        Some(exe.parent()?.join(NOMBRE_DLL))
    }

    /// Arranca SDL3 si se puede. `Err` = seguir con gilrs (con el motivo para el log).
    pub fn iniciar() -> Result<Self, String> {
        if std::env::var("CHIAKI_MANDOS").is_ok_and(|v| v.eq_ignore_ascii_case("gilrs")) {
            return Err("CHIAKI_MANDOS=gilrs".into());
        }
        let ruta = Self::ruta_dll().ok_or("cannot locate axolot.exe")?;
        if !ruta.is_file() {
            // Linux: SDL3 casi nunca va junto al ejecutable. Se prueba la carpeta privada del
            // paquete (`/usr/lib/axolot`, `/app/lib/axolot`) y después la del sistema por su
            // soname, que es lo que instalan las distros (`libsdl3-0`, `sdl3`, `SDL3`).
            #[cfg(not(windows))]
            if std::env::var_os("CHIAKI_SDL3").is_none() {
                let privada = ruta
                    .parent()
                    .map(|d| d.join("..").join("lib").join("axolot").join(NOMBRE_DLL))
                    .filter(|p| p.is_file());
                return Self::iniciar_con(privada.unwrap_or_else(|| PathBuf::from(NOMBRE_DLL)));
            }
            return Err(format!("{} not found", ruta.display()));
        }
        Self::iniciar_con(ruta)
    }

    pub fn iniciar_con(ruta: PathBuf) -> Result<Self, String> {
        let (tx_ini, rx_ini) = mpsc::channel::<Result<String, String>>();
        let (tx_nov, rx_nov) = mpsc::channel();
        let (tx_ord, rx_ord) = mpsc::channel();
        let vivo = Arc::new(AtomicBool::new(true));
        let sigue = Arc::clone(&vivo);
        let hilo = std::thread::Builder::new()
            .name("chiaki-input-sdl3".into())
            .spawn(move || {
                // SAFETY: la ruta apunta a SDL3 (la de PS-WRAP o la oficial).
                let api = match unsafe { Api::cargar(&ruta) } {
                    Ok(api) => api,
                    Err(e) => {
                        let _ = tx_ini.send(Err(e));
                        return;
                    }
                };
                match api.iniciar() {
                    Ok(v) => {
                        let _ = tx_ini.send(Ok(v));
                    }
                    Err(e) => {
                        let _ = tx_ini.send(Err(e));
                        return;
                    }
                }
                bucle(&api, &sigue, &tx_nov, &rx_ord);
                // SAFETY: todos los mandos ya están cerrados.
                unsafe { (api.quit)() };
            })
            .map_err(|e| e.to_string())?;
        let version = match rx_ini.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok(v)) => v,
            Ok(Err(e)) => {
                let _ = hilo.join();
                return Err(e);
            }
            Err(_) => {
                vivo.store(false, Ordering::Relaxed);
                return Err("SDL3 did not start in time".into());
            }
        };
        Ok(Self {
            novedades: Mutex::new(rx_nov),
            ordenes: Mutex::new(tx_ord),
            vivo,
            hilo: Mutex::new(Some(hilo)),
            version,
        })
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    /// Lo que ha pasado desde la última llamada.
    pub fn novedades(&self) -> Vec<Novedad> {
        self.novedades
            .lock()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default()
    }

    /// Vibración como `Controller::SetRumble` de chiaki-ng (`valor << 8`).
    pub fn vibrar(&self, id: u32, izquierdo: u8, derecho: u8, ms: u32) {
        if let Ok(tx) = self.ordenes.lock() {
            let _ = tx.send(Vibrar {
                id,
                izquierdo: u16::from(izquierdo) << 8,
                derecho: u16::from(derecho) << 8,
                ms,
            });
        }
    }
}

impl Drop for Sdl {
    fn drop(&mut self) {
        self.vivo.store(false, Ordering::Relaxed);
        if let Some(h) = self.hilo.get_mut().ok().and_then(Option::take) {
            let _ = h.join();
        }
    }
}

struct Abierto {
    gp: *mut c_void,
    ultimo: ControllerState,
    nombre: String,
    desvio: Desvio,
    resumido: Instant,
    /// Extra: cuándo se preguntó la batería por última vez (`None` = todavía no).
    bateria: Option<Instant>,
    /// Extra: botones de la cara por su letra, si no siguen el orden de Xbox (Nintendo).
    etiquetas: Option<[u32; 4]>,
}

/// Extra: clave del mando de SDL en `crate::bateria`.
fn clave_bateria(id: u32) -> String {
    format!("sdl3-{id}")
}

fn bucle(
    api: &Api,
    vivo: &AtomicBool,
    tx: &mpsc::Sender<Novedad>,
    ordenes: &mpsc::Receiver<Vibrar>,
) {
    let mut abiertos: HashMap<u32, Abierto> = HashMap::new();
    // Mandos de Sony (dualsense.rs) o que no se pudieron abrir: no reintentar.
    let mut ignorados: HashSet<u32> = HashSet::new();
    let mut buscar = Instant::now();
    let mut evento = [0u64; 16]; // SDL_Event: 128 bytes
    while vivo.load(Ordering::Relaxed) {
        bombear_mensajes();
        // SAFETY: SDL se usa solo desde este hilo.
        unsafe {
            (api.actualizar)();
            while (api.sacar_evento)(evento.as_mut_ptr().cast()) {}
        }

        let ahora = Instant::now();
        if ahora >= buscar {
            buscar = ahora + BUSQUEDA;
            for id in api.ids() {
                if abiertos.contains_key(&id) || ignorados.contains(&id) {
                    continue;
                }
                // SAFETY: id recién listado por SDL.
                let gp = unsafe { (api.abrir)(id) };
                if gp.is_null() {
                    tracing::warn!(
                        "controllers: SDL could not open controller {id}: {}",
                        Api::texto(unsafe { (api.error)() })
                    );
                    ignorados.insert(id);
                    continue;
                }
                // SAFETY: `gp` abierto arriba.
                let (vid, pid, nombre) = unsafe {
                    (
                        (api.fabricante)(gp),
                        (api.producto)(gp),
                        Api::texto((api.nombre)(gp)),
                    )
                };
                let mut info = GamepadDeviceInfo::from_vid_pid(
                    (vid != 0).then_some(vid),
                    (pid != 0).then_some(pid),
                );
                info.name = nombre_visible(vid, pid, nombre);
                info.guid = format!("sdl3-{vid:04x}{pid:04x}");
                let virtual_steam = api.virtual_de_steam(id, gp);
                if info.is_ps() && !virtual_steam {
                    // SAFETY: lo cerramos enseguida; dualsense.rs se encarga de él.
                    unsafe { (api.cerrar)(gp) };
                    ignorados.insert(id);
                    continue;
                }
                if info.is_ps() {
                    // Extra: Steam Input se quedó con el DualSense y dualsense.rs no lo ve. Se
                    // usa el mando virtual como uno genérico (con los atajos de Select).
                    crate::steam::marcar_dualsense_por_steam_input();
                    tracing::warn!(
                        "controllers: '{}' comes through Steam Input: no HD rumble, adaptive \
                         triggers, gyro or touchpad. It can be turned off in Steam → \
                         Axolot → Properties → Controller",
                        info.name
                    );
                    let generico = GamepadDeviceInfo::from_vid_pid(None, None);
                    info = GamepadDeviceInfo {
                        name: info.name,
                        guid: info.guid,
                        ..generico
                    };
                }
                if virtual_steam {
                    info.name = format!("{} (Steam Input)", info.name);
                }
                tracing::info!("controllers: SDL3 opens '{}' ({vid:04x}:{pid:04x})", info.name);
                let etiquetas = api.caras_de(gp);
                if etiquetas.is_some() {
                    tracing::info!(
                        "controllers: '{}' labels its face buttons in another order \
                         (used by label unless 'Buttons by position' is on)",
                        info.name
                    );
                }
                let estado = enderezado_de(api.leer_crudo(gp, etiquetas.as_ref()));
                abiertos.insert(
                    id,
                    Abierto {
                        gp,
                        ultimo: estado,
                        nombre: info.name.clone(),
                        desvio: Desvio::default(),
                        resumido: Instant::now(),
                        bateria: None,
                        etiquetas,
                    },
                );
                let _ = tx.send(Novedad::Conectado { id, info, estado });
            }
        }

        abiertos.retain(|&id, a| {
            // SAFETY: `a.gp` sigue abierto.
            if !unsafe { (api.conectado)(a.gp) } {
                unsafe { (api.cerrar)(a.gp) };
                crate::bateria::quitar(&clave_bateria(id));
                let _ = tx.send(Novedad::Desconectado(id));
                return false;
            }
            if let Some(f) = api.bateria {
                if a.bateria.is_none_or(|t| t.elapsed() >= BATERIA_CADA) {
                    a.bateria = Some(Instant::now());
                    let mut porcentaje: c_int = -1;
                    // SAFETY: mando abierto; SDL escribe un int.
                    let estado = unsafe { f(a.gp, &mut porcentaje) };
                    match crate::bateria::de_sdl(&a.nombre, estado, porcentaje) {
                        Some(b) => crate::bateria::anotar(&clave_bateria(id), b),
                        None => crate::bateria::quitar(&clave_bateria(id)),
                    }
                }
            }
            let crudo = api.leer_crudo(a.gp, a.etiquetas.as_ref());
            a.desvio.anotar(&crudo);
            if a.resumido.elapsed() >= DESVIO_CADA {
                a.resumido = Instant::now();
                if let Some(r) = a.desvio.resumen() {
                    let g = enderezado();
                    tracing::info!(
                        "controllers: '{}' drifts when pushed straight: {r} ({})",
                        a.nombre,
                        if g > 0 {
                            format!("chiaki straightens it up to {g}°")
                        } else {
                            "straightening is off in Settings".to_owned()
                        }
                    );
                }
            }
            let estado = enderezado_de(crudo);
            if !estado.equals(&a.ultimo) {
                a.ultimo = estado;
                let _ = tx.send(Novedad::Estado { id, estado });
            }
            true
        });

        for v in ordenes.try_iter() {
            if let Some(a) = abiertos.get(&v.id) {
                // SAFETY: mando abierto; SDL ignora mandos sin vibración.
                unsafe { (api.vibrar)(a.gp, v.izquierdo, v.derecho, v.ms.max(1)) };
            }
        }

        std::thread::sleep(INTERVALO);
    }
    for (id, a) in abiertos {
        // SAFETY: se cierra cada mando una sola vez.
        unsafe { (api.cerrar)(a.gp) };
        crate::bateria::quitar(&clave_bateria(id));
    }
}

/// Atiende los mensajes de Windows del hilo (avisos de mandos conectados/desconectados que
/// SDL recibe en su ventana oculta).
#[cfg(windows)]
fn bombear_mensajes() {
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
    };
    let mut msg = MSG::default();
    // SAFETY: cola de mensajes de este hilo.
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(not(windows))]
fn bombear_mensajes() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapeo_como_chiaki_ng() {
        let s = estado_desde(
            |b| matches!(b, 0 | 5 | 4 | 9),
            |e| match e {
                EJE_IZQ_Y => 32767, // stick izquierdo abajo del todo
                EJE_DER_X => -32768,
                EJE_L2 => 32767,
                EJE_R2 => 16384,
                _ => 0,
            },
        );
        assert_eq!(
            s.buttons,
            BUTTON_CROSS | BUTTON_PS | BUTTON_SHARE | BUTTON_L1
        );
        // SDL y la PS: Y abajo = positivo, sin invertir.
        assert_eq!(s.left_y, 32767);
        assert_eq!(s.left_x, 0);
        assert_eq!(s.right_x, -32768);
        assert_eq!(s.l2_state, 255);
        assert_eq!(s.r2_state, 128);
    }

    #[test]
    fn enderezar_corrige_casi_recto() {
        let g = f32::from(RECTO_GRADOS);
        // Lo medido con el 8BitDo: arriba del todo con un 25 % a la derecha (~14°).
        assert_eq!(enderezar(8000, -32768, g), (0, -32767));
        assert_eq!(enderezar(-8000, -32768, g), (0, -32767));
        assert_eq!(enderezar(32767, 7000, g), (32767, 0));
        // Recto ya estaba bien.
        assert_eq!(enderezar(0, 32767, g), (0, 32767));
        assert_eq!(enderezar(-32768, 0, g), (-32767, 0));
        // Diagonal: igual.
        let (x, y) = enderezar(23170, -23170, g);
        assert!((x - 23170).abs() <= 2 && (y + 23170).abs() <= 2, "{x} {y}");
        // 30°: sigue inclinado, pero menos (22,5°).
        let (x, y) = enderezar(28377, 16384, g);
        let grados = f32::from(y).atan2(f32::from(x)).to_degrees();
        assert!((grados - 22.5).abs() < 0.5, "{grados}");
        // Poca inclinación (apuntar fino): sin cambios.
        assert_eq!(enderezar(3000, 1000, g), (3000, 1000));
        assert_eq!(enderezar(0, 0, g), (0, 0));
        // Apagado: tal cual.
        assert_eq!(enderezar(8000, -32768, 0.0), (8000, -32768));
    }

    #[test]
    fn enderezar_es_continuo() {
        let g = f32::from(RECTO_GRADOS);
        // Sin saltos al girar la palanca a fondo ni al ir inclinándola.
        let mut anterior = enderezar(32767, 0, g);
        for paso in 1..=900 {
            let a = (paso as f32 / 10.0).to_radians();
            let actual = enderezar((32767.0 * a.cos()) as i16, (32767.0 * a.sin()) as i16, g);
            let salto = (f32::from(actual.0) - f32::from(anterior.0))
                .hypot(f32::from(actual.1) - f32::from(anterior.1));
            assert!(salto < 1500.0, "salto de {salto} a {}°", paso as f32 / 10.0);
            anterior = actual;
        }
        let mut anterior = enderezar(0, 0, g);
        for v in (0..=32767).step_by(200) {
            let actual = enderezar(v / 4, v, g);
            let salto = (f32::from(actual.0) - f32::from(anterior.0))
                .hypot(f32::from(actual.1) - f32::from(anterior.1));
            assert!(salto < 1500.0, "salto de {salto} en {v}");
            anterior = actual;
        }
    }

    #[test]
    fn mide_lo_que_se_tuerce_la_palanca() {
        let mut d = Desvio::default();
        let mut s = ControllerState::default();
        // Izquierda arriba con un 25 % a la derecha (~14°), derecha recta a la derecha.
        (s.left_x, s.left_y) = (8000, -32000);
        (s.right_x, s.right_y) = (32767, 300);
        for _ in 0..DESVIO_MUESTRAS {
            d.anotar(&s);
        }
        let r = d.resumen().unwrap();
        assert_eq!(r, "left stick up: 14° to the right", "{r}");
        // Tras resumir se vacía; pocas lecturas no cuentan.
        assert_eq!(d.resumen(), None);
        d.anotar(&s);
        assert_eq!(d.resumen(), None);
        // A medio recorrido o en diagonal no se mide.
        assert_eq!(inclinacion(4000, -16000), None);
        assert_eq!(inclinacion(23170, -23170), None);
        assert_eq!(inclinacion(-6000, 32000).map(|(d, _)| d), Some(1));
    }

    #[test]
    fn botones_por_etiqueta_o_por_posicion() {
        // Xbox (A abajo) y PS (✕ abajo): igual que por posición.
        assert_eq!(caras_por_etiqueta([1, 2, 3, 4]), Some(CARAS_POSICION));
        assert_eq!(caras_por_etiqueta([5, 6, 7, 8]), Some(CARAS_POSICION));
        // Nintendo: abajo B, derecha A, izquierda Y, arriba X.
        let nintendo = caras_por_etiqueta([2, 1, 4, 3]).unwrap();
        assert_eq!(nintendo, [BUTTON_MOON, BUTTON_CROSS, BUTTON_PYRAMID, BUTTON_BOX]);
        // Sin etiqueta o repetidas: no se usan.
        assert_eq!(caras_por_etiqueta([0, 1, 3, 4]), None);
        assert_eq!(caras_por_etiqueta([1, 1, 3, 4]), None);
        // Apretar el botón de la derecha (EAST = 1) de un mando de Nintendo.
        let s = estado_con_caras(|b| b == 1, |_| 0, &nintendo);
        assert_eq!(s.buttons, BUTTON_CROSS);
        let s = estado_con_caras(|b| b == 1, |_| 0, &CARAS_POSICION);
        assert_eq!(s.buttons, BUTTON_MOON);
        // El resto de botones no cambia.
        let s = estado_con_caras(|b| b == 9, |_| 0, &nintendo);
        assert_eq!(s.buttons, BUTTON_L1);
    }

    #[test]
    fn gatillos_como_chiaki_ng() {
        assert_eq!(gatillo(0), 0);
        assert_eq!(gatillo(32767), 255);
        assert_eq!(gatillo(-5), 0);
    }

    /// Prueba con la SDL3 de verdad y los mandos conectados (no envía nada a ninguna consola).
    /// `CHIAKI_SDL3=ruta\SDL3.dll cargo test -p chiaki-input sdl_real -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn sdl_real() {
        let ruta = Sdl::ruta_dll().expect("CHIAKI_SDL3");
        let sdl = Sdl::iniciar_con(ruta).expect("SDL3");
        println!("SDL {}", sdl.version());
        let segundos: u64 = std::env::var("CHIAKI_SDL3_SEGUNDOS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(2);
        let fin = Instant::now() + Duration::from_secs(segundos);
        let inicio = Instant::now();
        while Instant::now() < fin {
            for n in sdl.novedades() {
                match n {
                    Novedad::Estado { estado: e, .. } => println!(
                        "{:6} ms izq ({:6},{:6}) der ({:6},{:6}) L2 {:3} R2 {:3} botones {:#x}",
                        inicio.elapsed().as_millis(),
                        e.left_x,
                        e.left_y,
                        e.right_x,
                        e.right_y,
                        e.l2_state,
                        e.r2_state,
                        e.buttons
                    ),
                    otra => println!("{otra:?}"),
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn nombres_genericos_de_xinput() {
        assert_eq!(
            nombre_visible(0x2dc8, 0x310b, "XInput Controller #1".into()),
            "8BitDo Ultimate 2"
        );
        assert_eq!(
            nombre_visible(0x045e, 0x028e, "XInput Controller #2".into()),
            "Mando Xbox"
        );
        assert_eq!(
            nombre_visible(0x2dc8, 0x310b, "8BitDo Ultimate 2C".into()),
            "8BitDo Ultimate 2C"
        );
    }
}
