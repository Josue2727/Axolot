// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Extra: lo que pasa con cada clip guardado (Ajustes → Extras → Grabación).
//!
//! - Un sonido corto al guardarlo: one of three from Kenney's CC0 Interface Sounds (see
//!   `assets/sonidos/LEEME.md`; Burbuja de entrada) o uno tuyo ([`poner_propio`]).
//! - Moverlo a la carpeta de clips elegida.
//! - Name it from a format ([`nombre_con_plantilla`]; by default the game and the date:
//!   `Astro Bot 2026-11-27 18-30-05.mp4`).
//! - Mandar a la Papelera los clips de Axolot con más de N días.
//!
//! El sonido viene encendido; lo demás, apagado. Los ajustes se leen en el momento de guardar
//! cada clip, así que vale lo último que elegiste (también en el visor de capturadora).

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

/// Sonidos para el clip guardado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sonido {
    Destello,
    Burbuja,
    Cristal,
    /// El que eligió el usuario (la copia está en [`archivo_propio`]).
    Propio,
}

const DESTELLO: &[u8] = include_bytes!("../assets/sonidos/clip-destello.wav");
const BURBUJA: &[u8] = include_bytes!("../assets/sonidos/clip-burbuja.wav");
const CRISTAL: &[u8] = include_bytes!("../assets/sonidos/clip-cristal.wav");

/// El sonido propio que se mandó a sonar: tiene que seguir vivo mientras suena.
#[cfg(windows)]
static SONANDO: Mutex<Option<Vec<u8>>> = Mutex::new(None);

impl Sonido {
    /// Los que trae Axolot.
    pub const TODOS: [Sonido; 3] = [Sonido::Destello, Sonido::Burbuja, Sonido::Cristal];

    /// Lo que se guarda en los ajustes.
    pub fn id(self) -> &'static str {
        match self {
            Sonido::Destello => "destello",
            Sonido::Burbuja => "burbuja",
            Sonido::Cristal => "cristal",
            Sonido::Propio => "propio",
        }
    }

    /// Clave de traducción del nombre.
    pub fn clave_nombre(self) -> &'static str {
        match self {
            Sonido::Destello => "settings.extras.clip_sound_flash",
            Sonido::Burbuja => "settings.extras.clip_sound_bubble",
            Sonido::Cristal => "settings.extras.clip_sound_crystal",
            Sonido::Propio => "settings.extras.clip_sound_custom",
        }
    }

    /// El de los ajustes (Burbuja si está vacío o es desconocido).
    pub fn de(id: &str) -> Sonido {
        let id = id.trim();
        if id == Sonido::Propio.id() {
            return Sonido::Propio;
        }
        Sonido::TODOS
            .into_iter()
            .find(|s| s.id() == id)
            .unwrap_or(Sonido::Burbuja)
    }

    /// El WAV que trae Axolot (el propio, si falta, suena como Burbuja).
    fn incluido(self) -> &'static [u8] {
        match self {
            Sonido::Destello => DESTELLO,
            Sonido::Burbuja | Sonido::Propio => BURBUJA,
            Sonido::Cristal => CRISTAL,
        }
    }

    /// Linux: lo suena con el reproductor de PipeWire, PulseAudio o ALSA que haya (`pw-play`,
    /// `paplay` o `aplay`), sin esperar. Los incluidos se escriben una vez en la carpeta de
    /// datos. Pendiente: sonarlo con cpal y no depender de esos programas (en Flatpak no están).
    #[cfg(not(windows))]
    pub fn sonar(self) {
        let propio = archivo_propio();
        let ruta = if self == Sonido::Propio && std::fs::read(&propio).is_ok_and(|d| es_wav(&d)) {
            propio
        } else {
            if self == Sonido::Propio {
                tracing::warn!("plus: custom clip sound is missing; playing Bubble");
            }
            let incluido = if self == Sonido::Propio { Sonido::Burbuja } else { self };
            let ruta = crate::carpeta_datos().join(format!("sonido-{}.wav", incluido.id()));
            if !ruta.is_file() && std::fs::write(&ruta, incluido.incluido()).is_err() {
                tracing::warn!("plus: could not write the clip sound to {}", ruta.display());
                return;
            }
            ruta
        };
        let sono = ["pw-play", "paplay", "aplay"].into_iter().any(|programa| {
            std::process::Command::new(programa)
                .arg(&ruta)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .is_ok()
        });
        if !sono {
            tracing::warn!("plus: could not play the clip sound (no pw-play, paplay or aplay)");
        }
    }

    /// Lo suena sin esperar (por el dispositivo de sonido de Windows).
    #[cfg(windows)]
    pub fn sonar(self) {
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::HMODULE;
        use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
        let mut sonando = SONANDO.lock().unwrap_or_else(|e| e.into_inner());
        let propio = (self == Sonido::Propio)
            .then(|| std::fs::read(archivo_propio()).ok())
            .flatten()
            .filter(|d| es_wav(d));
        if self == Sonido::Propio && propio.is_none() {
            tracing::warn!("plus: custom clip sound is missing; playing Bubble");
        }
        let datos: &[u8] = match propio {
            Some(d) => {
                // El anterior se suelta abajo: antes hay que callarlo.
                callar();
                sonando.insert(d).as_slice()
            }
            None => self.incluido(),
        };
        // SAFETY: con SND_MEMORY el primer argumento apunta a un WAV en memoria. Los incluidos
        // son estáticos y el propio queda en `SONANDO` hasta que se calla para cambiarlo, así
        // que sigue vivo mientras suena (SND_ASYNC).
        let ok = unsafe {
            PlaySoundW(
                PCWSTR(datos.as_ptr().cast()),
                HMODULE::default(),
                SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
            )
        };
        if !ok.as_bool() {
            tracing::warn!("plus: could not play the clip sound");
        }
    }
}

/// Corta el sonido que esté sonando en este proceso.
#[cfg(windows)]
fn callar() {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::Media::Audio::{PlaySoundW, SND_FLAGS};
    // SAFETY: sin sonido (NULL) PlaySound solo detiene el que esté sonando.
    unsafe {
        let _ = PlaySoundW(PCWSTR::null(), HMODULE::default(), SND_FLAGS(0));
    }
}

/// Dónde queda la copia del sonido propio (en la carpeta de datos de Axolot).
pub fn archivo_propio() -> PathBuf {
    crate::carpeta_datos().join("sonido-clip.wav")
}

/// ¿Hay un sonido propio guardado?
pub fn hay_propio() -> bool {
    archivo_propio().is_file()
}

/// Un WAV de hasta este tamaño se usa tal cual; si pesa más, se recorta con ffmpeg.
pub const WAV_MAX: u64 = 5 * 1024 * 1024;
/// Segundos que se guardan al convertir con ffmpeg.
pub const SEGUNDOS_MAX: u32 = 5;
/// Más grande que esto ni se intenta (un video largo, por ejemplo).
const ORIGEN_MAX: u64 = 2 * 1024 * 1024 * 1024;

/// Por qué no se pudo usar un sonido propio.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorSonido {
    /// No es WAV y no hay ffmpeg para convertirlo.
    SinFfmpeg,
    /// Demasiado grande (y sin ffmpeg para recortarlo).
    Grande,
    /// ffmpeg no encontró audio que leer.
    NoEsAudio,
    /// No se pudo leer o escribir el archivo.
    Archivo(String),
}

impl ErrorSonido {
    /// El texto para el aviso.
    pub fn texto(&self) -> String {
        match self {
            ErrorSonido::SinFfmpeg => {
                chiaki_i18n::t!("settings.extras.clip_sound_err_no_ffmpeg").to_owned()
            }
            ErrorSonido::Grande => chiaki_i18n::t!("settings.extras.clip_sound_err_big").to_owned(),
            ErrorSonido::NoEsAudio => {
                chiaki_i18n::t!("settings.extras.clip_sound_err_not_audio").to_owned()
            }
            ErrorSonido::Archivo(e) => {
                chiaki_i18n::t!("settings.extras.clip_sound_err_file", error = e)
            }
        }
    }
}

/// ¿Empieza como un WAV (`RIFF….WAVE`)?
pub fn es_wav(datos: &[u8]) -> bool {
    datos.len() >= 12 && &datos[..4] == b"RIFF" && &datos[8..12] == b"WAVE"
}

/// Usa `origen` como sonido del clip. Un WAV de hasta 5 MB se copia tal cual; lo demás (MP3,
/// OGG, M4A, el audio de un video o un WAV grande) se convierte con ffmpeg, solo los primeros
/// 5 segundos. Se guarda una copia, así que el original se puede mover o borrar.
///
/// Con ffmpeg puede tardar: llamarlo fuera del hilo de la interfaz.
pub fn poner_propio(origen: &Path) -> Result<(), ErrorSonido> {
    let ffmpeg = crate::vertical::ffmpeg();
    preparar(origen, &archivo_propio(), ffmpeg.as_deref())?;
    tracing::info!(
        "plus: custom clip sound saved ({})",
        if ffmpeg.is_some() {
            "ffmpeg available"
        } else {
            "no ffmpeg"
        }
    );
    Ok(())
}

fn preparar(origen: &Path, destino: &Path, ffmpeg: Option<&Path>) -> Result<(), ErrorSonido> {
    use std::io::Read;
    let io = |e: std::io::Error| ErrorSonido::Archivo(e.to_string());
    let tam = std::fs::metadata(origen).map_err(io)?.len();
    if tam > ORIGEN_MAX {
        return Err(ErrorSonido::Grande);
    }
    let mut cabecera = Vec::with_capacity(12);
    std::fs::File::open(origen)
        .map_err(io)?
        .take(12)
        .read_to_end(&mut cabecera)
        .map_err(io)?;
    let wav = es_wav(&cabecera);
    if let Some(d) = destino.parent() {
        std::fs::create_dir_all(d).map_err(io)?;
    }
    // Primero a un temporal: si algo falla, el sonido de antes sigue como estaba.
    let temporal = destino.with_extension("nuevo.wav");
    if wav && tam <= WAV_MAX {
        std::fs::copy(origen, &temporal).map_err(io)?;
    } else {
        let Some(ffmpeg) = ffmpeg else {
            return Err(if wav {
                ErrorSonido::Grande
            } else {
                ErrorSonido::SinFfmpeg
            });
        };
        convertir(ffmpeg, origen, &temporal)?;
    }
    std::fs::rename(&temporal, destino).map_err(|e| {
        let _ = std::fs::remove_file(&temporal);
        io(e)
    })
}

/// Pasa `origen` a WAV PCM de 16 bits con ffmpeg (los primeros [`SEGUNDOS_MAX`] segundos).
fn convertir(ffmpeg: &Path, origen: &Path, destino: &Path) -> Result<(), ErrorSonido> {
    #[cfg(not(windows))]
    use crate::linux::CommandExt;
    #[cfg(windows)]
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const SIN_VENTANA: u32 = 0x0800_0000;
    let salida = Command::new(ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-i"])
        .arg(origen)
        .args(["-vn", "-map_metadata", "-1", "-t"])
        .arg(SEGUNDOS_MAX.to_string())
        .args(["-ac", "2", "-ar", "48000", "-c:a", "pcm_s16le", "-f", "wav"])
        .arg(destino)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .creation_flags(SIN_VENTANA)
        .output()
        .map_err(|e| ErrorSonido::Archivo(e.to_string()))?;
    // Un WAV sin muestras es solo la cabecera (44 bytes).
    let con_audio = std::fs::metadata(destino).is_ok_and(|m| m.len() > 44);
    if !salida.status.success() || !con_audio {
        let _ = std::fs::remove_file(destino);
        let error = String::from_utf8_lossy(&salida.stderr);
        let ultima = error.lines().last().unwrap_or("").trim();
        tracing::warn!("plus: ffmpeg could not convert the clip sound: {ultima}");
        return Err(ErrorSonido::NoEsAudio);
    }
    Ok(())
}

/// Las opciones de clips de los ajustes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Opciones {
    pub sonido: Option<Sonido>,
    pub carpeta: Option<PathBuf>,
    pub nombre_con_juego: bool,
    /// The name format (`{game} {date} {time}`…); empty = [`PLANTILLA_POR_DEFECTO`].
    pub plantilla: String,
    pub retencion_dias: u32,
}

impl Opciones {
    pub fn de(s: &chiaki_settings::Settings) -> Opciones {
        let carpeta = s.plus_clips_carpeta();
        Opciones {
            sonido: s
                .plus_clip_sonido()
                .then(|| Sonido::de(&s.plus_clip_sonido_tipo())),
            carpeta: Some(carpeta.trim())
                .filter(|c| !c.is_empty())
                .map(PathBuf::from),
            nombre_con_juego: s.plus_clip_nombre(),
            plantilla: s.plus_clip_plantilla(),
            retencion_dias: s.plus_clips_retencion().clamp(0, 3650) as u32,
        }
    }

    /// Las de ahora (relee los ajustes).
    pub fn leer() -> Opciones {
        chiaki_settings::Settings::open(None)
            .map(|s| Opciones::de(&s))
            .unwrap_or_default()
    }

    /// ¿Hay que mover o renombrar el clip?
    pub fn mueve(&self) -> bool {
        self.carpeta.is_some() || self.nombre_con_juego
    }
}

/// El juego que se está jugando (lo pone la presencia de Discord cuando la consola lo dice).
static JUEGO: Mutex<Option<String>> = Mutex::new(None);

/// Anota el juego en curso (`None` = menú o sin sesión).
pub fn poner_juego(juego: Option<String>) {
    *JUEGO.lock().unwrap_or_else(|e| e.into_inner()) = juego;
}

pub fn juego() -> Option<String> {
    JUEGO.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Extra: el nombre de los clips sin juego: la consola («PS5», «Xbox»…). Lo pone el visor de
/// la capturadora según la consola que llega por ella, y Remote Play según la consola.
static CONSOLA: Mutex<&str> = Mutex::new("PS5");

/// Anota la consola para los clips sin juego.
pub fn poner_consola(nombre: &'static str) {
    *CONSOLA.lock().unwrap_or_else(|e| e.into_inner()) = nombre;
}

fn consola() -> &'static str {
    *CONSOLA.lock().unwrap_or_else(|e| e.into_inner())
}

/// Un nombre de juego que sirve como nombre de archivo en Windows (sin juego, la consola).
pub fn limpiar_nombre(juego: &str) -> String {
    limpiar_con(juego, consola())
}

/// Como [`limpiar_nombre`], con `respaldo` si no queda nada del juego.
fn limpiar_con(juego: &str, respaldo: &str) -> String {
    let limpio: String = juego
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let limpio = limpio.split_whitespace().collect::<Vec<_>>().join(" ");
    let limpio: String = limpio.chars().take(80).collect();
    let limpio = limpio.trim_end_matches(['.', ' ']).to_owned();
    if limpio.is_empty() {
        respaldo.to_owned()
    } else {
        limpio
    }
}

/// The name format Axolot always used: `Astro Bot 2026-11-27 18-30-05`.
pub const PLANTILLA_POR_DEFECTO: &str = "{game} {date} {time}";

/// Ready-made name formats for the settings: the default one, date first (the files sort by
/// date), with the console, and the consoles' own style.
pub const PLANTILLAS: [&str; 4] = [
    PLANTILLA_POR_DEFECTO,
    "{date} {time} {game}",
    "{game} ({console}) {date} {time}",
    "{game}_{year}{month}{day}{hour}{minute}{second}",
];

/// The variables a name format can use, as the settings list them.
pub const VARIABLES: &str =
    "{game} {console} {date} {time} {year} {month} {day} {hour} {minute} {second} {duration}";

/// Windows refuses these as file names, with any extension.
const RESERVADOS: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// What fills a name format.
#[derive(Clone, Copy, Debug)]
pub struct Datos<'a> {
    /// The game (`None` or blank: the console's name instead).
    pub juego: Option<&'a str>,
    /// «PS5», «Xbox»…
    pub consola: &'a str,
    /// Local date and time: year, month, day, hour, minute, second.
    pub fecha: (u16, u16, u16, u16, u16, u16),
    /// How long the clip is, if known.
    pub segundos: Option<u32>,
}

/// `Juego 2026-11-27 18-30-05.ext` (o `PS5 …` sin juego: la consola, ver [`poner_consola`]).
pub fn nombre_con(juego: Option<&str>, f: (u16, u16, u16, u16, u16, u16), ext: &str) -> String {
    let datos = Datos { juego, consola: consola(), fecha: f, segundos: None };
    nombre_con_plantilla(PLANTILLA_POR_DEFECTO, &datos, ext)
}

/// The file name a name format gives (see [`VARIABLES`]), safe on Windows and Linux. A word in
/// braces that is not a variable stays as it is; a blank format, or one that leaves nothing,
/// gives the default name.
pub fn nombre_con_plantilla(plantilla: &str, d: &Datos, ext: &str) -> String {
    let plantilla = if plantilla.trim().is_empty() {
        PLANTILLA_POR_DEFECTO
    } else {
        plantilla
    };
    let mut nombre = String::new();
    let mut resto = plantilla;
    while let Some(i) = resto.find('{') {
        nombre.push_str(&resto[..i]);
        let tras = &resto[i + 1..];
        let Some(j) = tras.find('}') else {
            nombre.push_str(&resto[i..]);
            resto = "";
            break;
        };
        match variable(&tras[..j], d) {
            Some(valor) => nombre.push_str(&valor),
            None => nombre.push_str(&resto[i..i + j + 2]),
        }
        resto = &tras[j + 1..];
    }
    nombre.push_str(resto);
    // The same cleaning as a game's name, with room for a longer format.
    let limpio: String = nombre
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let limpio = limpio.split_whitespace().collect::<Vec<_>>().join(" ");
    let limpio: String = limpio.chars().take(150).collect();
    let mut limpio = limpio.trim_end_matches(['.', ' ']).to_owned();
    if limpio.is_empty() {
        return if plantilla == PLANTILLA_POR_DEFECTO {
            format!("{}{}", d.consola, punto(ext))
        } else {
            nombre_con_plantilla(PLANTILLA_POR_DEFECTO, d, ext)
        };
    }
    let base = limpio.split('.').next().unwrap_or_default().trim_end();
    if RESERVADOS.iter().any(|r| r.eq_ignore_ascii_case(base)) {
        limpio.insert(0, '_');
    }
    format!("{limpio}{}", punto(ext))
}

fn punto(ext: &str) -> String {
    if ext.is_empty() {
        String::new()
    } else {
        format!(".{ext}")
    }
}

/// The value of one `{variable}` (`None` if it is not one).
fn variable(nombre: &str, d: &Datos) -> Option<String> {
    let (anio, mes, dia, h, m, s) = d.fecha;
    Some(match nombre.trim().to_ascii_lowercase().as_str() {
        "game" => limpiar_con(d.juego.unwrap_or(""), d.consola),
        "console" => d.consola.to_owned(),
        "date" => format!("{anio:04}-{mes:02}-{dia:02}"),
        "time" => format!("{h:02}-{m:02}-{s:02}"),
        "year" => format!("{anio:04}"),
        "month" => format!("{mes:02}"),
        "day" => format!("{dia:02}"),
        "hour" => format!("{h:02}"),
        "minute" => format!("{m:02}"),
        "second" => format!("{s:02}"),
        "duration" => d.segundos.map(|s| format!("{s}s")).unwrap_or_default(),
        _ => return None,
    })
}

#[cfg(not(windows))]
pub(crate) fn ahora_local() -> (u16, u16, u16, u16, u16, u16) {
    crate::linux::hora_local()
}

#[cfg(windows)]
pub(crate) fn ahora_local() -> (u16, u16, u16, u16, u16, u16) {
    // SAFETY: consulta de la hora local sin efectos.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// Una ruta que no pisa otra: « (2)», « (3)»…
pub fn ruta_libre(ruta: PathBuf) -> PathBuf {
    if !ruta.exists() {
        return ruta;
    }
    let base = ruta
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = ruta
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (2..1000)
        .map(|n| ruta.with_file_name(format!("{base} ({n}){ext}")))
        .find(|r| !r.exists())
        .unwrap_or(ruta)
}

/// Dónde debería quedar el clip según las opciones (`None` = donde lo dejó OBS). `segundos`:
/// how long the clip is, for `{duration}`.
pub fn destino(
    clip: &Path,
    o: &Opciones,
    juego: Option<&str>,
    segundos: Option<u32>,
) -> Option<PathBuf> {
    destino_a(clip, o, juego, segundos, ahora_local())
}

fn destino_a(
    clip: &Path,
    o: &Opciones,
    juego: Option<&str>,
    segundos: Option<u32>,
    hora: (u16, u16, u16, u16, u16, u16),
) -> Option<PathBuf> {
    if !o.mueve() {
        return None;
    }
    let carpeta = o
        .carpeta
        .clone()
        .or_else(|| clip.parent().map(Path::to_path_buf))?;
    let nombre = if o.nombre_con_juego {
        let ext = clip
            .extension()
            .map(|e| e.to_string_lossy().into_owned())
            .unwrap_or_default();
        let datos = Datos { juego, consola: consola(), fecha: hora, segundos };
        nombre_con_plantilla(&o.plantilla, &datos, &ext)
    } else {
        clip.file_name()?.to_string_lossy().into_owned()
    };
    Some(carpeta.join(nombre))
}

/// Mueve el clip a `destino` (reintenta mientras OBS lo tenga abierto; entre discos copia y
/// borra). Devuelve dónde quedó: si no se pudo (carpeta sin permiso, disco lleno o
/// desconectado), el clip se queda donde estaba y no se pierde.
pub fn colocar(clip: &Path, destino: &Path) -> PathBuf {
    colocar_con(clip, destino, 5, Duration::from_secs(1))
}

fn colocar_con(clip: &Path, destino: &Path, intentos: u32, pausa: Duration) -> PathBuf {
    if clip == destino {
        return clip.to_path_buf();
    }
    if let Some(c) = destino.parent() {
        if let Err(e) = std::fs::create_dir_all(c) {
            tracing::warn!("plus: could not create {}: {e}", c.display());
            return clip.to_path_buf();
        }
    }
    let destino = ruta_libre(destino.to_path_buf());
    for _ in 0..intentos {
        if std::fs::rename(clip, &destino).is_ok() {
            tracing::info!("plus: clip moved to {}", destino.display());
            return destino;
        }
        // Otro disco: copiar y borrar el original (si la copia quedó a medias, por ejemplo con
        // el disco lleno, se borra la copia y el original sigue).
        match std::fs::copy(clip, &destino) {
            Ok(_) => {
                let _ = std::fs::remove_file(clip);
                tracing::info!("plus: clip copied to {}", destino.display());
                return destino;
            }
            Err(e) => {
                let _ = std::fs::remove_file(&destino);
                tracing::debug!("plus: clip copy to {} failed: {e}", destino.display());
            }
        }
        std::thread::sleep(pausa);
    }
    tracing::warn!("plus: could not move clip {}", clip.display());
    clip.to_path_buf()
}

fn lista() -> PathBuf {
    crate::carpeta_datos().join("clips-axolot.txt")
}

/// Anota un clip guardado por Axolot (solo esos se borran por antigüedad).
pub fn apuntar(clip: &Path) {
    use std::io::Write;
    let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(lista())
    else {
        return;
    };
    let _ = writeln!(f, "{}", clip.display());
}

/// Clips apuntados que existen y tienen más de `dias` días.
pub fn caducados(texto: &str, dias: u32, ahora: SystemTime) -> Vec<PathBuf> {
    if dias == 0 {
        return Vec::new();
    }
    let limite = Duration::from_secs(u64::from(dias) * 86_400);
    let mut v: Vec<PathBuf> = texto
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(PathBuf::from)
        .filter(|p| {
            std::fs::metadata(p)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| ahora.duration_since(t).ok())
                .is_some_and(|edad| edad > limite)
        })
        .collect();
    v.sort();
    v.dedup();
    v
}

/// Manda a la Papelera los clips de Axolot con más de `dias` días. Devuelve (cuántos,
/// bytes).
pub fn limpiar_viejos(dias: u32) -> Result<(usize, u64), String> {
    let texto = std::fs::read_to_string(lista()).unwrap_or_default();
    let viejos = caducados(&texto, dias, SystemTime::now());
    if !viejos.is_empty() {
        let bytes: u64 = viejos
            .iter()
            .filter_map(|p| std::fs::metadata(p).ok())
            .map(|m| m.len())
            .sum();
        crate::retencion::a_la_papelera(&viejos)?;
        tracing::info!("plus: {} old clips moved to the Recycle Bin", viejos.len());
        guardar_lista_sin_borrados(&texto);
        return Ok((viejos.len(), bytes));
    }
    guardar_lista_sin_borrados(&texto);
    Ok((0, 0))
}

/// La lista se queda solo con los clips que siguen existiendo.
fn guardar_lista_sin_borrados(texto: &str) {
    let quedan = lista_sin_borrados(texto);
    if quedan != texto {
        let _ = std::fs::write(lista(), quedan);
    }
}

/// ¿Se puede saber ahora si `p` se borró? Solo si su carpeta está: con el disco desconectado
/// (un USB, una unidad de red caída) no está, y la entrada se queda para cuando vuelva.
fn alcanzable(p: &Path) -> bool {
    p.parent().is_some_and(Path::is_dir)
}

/// Las entradas que siguen valiendo: el archivo existe, o su disco no está conectado ahora.
/// Quita las líneas vacías, las rutas relativas (no son de Axolot) y las repetidas.
pub fn lista_sin_borrados(texto: &str) -> String {
    let mut vistas = std::collections::HashSet::new();
    texto
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .filter(|l| {
            let p = Path::new(l);
            p.is_absolute() && (p.is_file() || !alcanzable(p))
        })
        .filter(|l| vistas.insert(clave(Path::new(l))))
        .map(|l| format!("{l}\n"))
        .collect()
}

/// Extensiones de video que OBS puede grabar (FLV, MKV, MP4, MOV, MPEG-TS; los MP4/MOV
/// fragmentados e híbridos también son `.mp4`/`.mov`).
const EXTENSIONES_VIDEO: [&str; 6] = ["mp4", "mkv", "mov", "flv", "ts", "m4v"];

/// ¿Es un video de los que graba OBS?
pub fn es_video(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONES_VIDEO.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Ruta para comparar: en Windows sin distinguir mayúsculas ni `/` de `\`.
fn clave(p: &Path) -> String {
    let s = p.to_string_lossy();
    if cfg!(windows) {
        s.replace('/', "\\").to_lowercase()
    } else {
        s.into_owned()
    }
}

/// Para reconocer clips en una carpeta de grabaciones sin suponer cómo los nombra OBS: los que
/// apuntó Axolot y los que empiezan con el prefijo de clips del perfil de OBS (`RecRBPrefix`).
#[derive(Debug, Clone, Default)]
pub struct Reconocer {
    prefijo: String,
    apuntados: std::collections::HashSet<String>,
}

impl Reconocer {
    /// Con el prefijo dado y la lista de clips de Axolot en `texto`.
    pub fn con(prefijo: &str, texto: &str) -> Reconocer {
        Reconocer {
            prefijo: prefijo.trim().to_lowercase(),
            apuntados: texto
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(|l| clave(Path::new(l)))
                .collect(),
        }
    }

    /// Con el perfil activo de OBS y `clips-axolot.txt`.
    pub fn ahora() -> Reconocer {
        let prefijo = crate::obs::perfil()
            .map(|p| p.prefijo_clips)
            .unwrap_or_else(|| crate::obs::PREFIJO_CLIPS.to_owned());
        Reconocer::con(
            &prefijo,
            &std::fs::read_to_string(lista()).unwrap_or_default(),
        )
    }

    pub fn es_clip(&self, p: &Path) -> bool {
        if self.apuntados.contains(&clave(p)) {
            return true;
        }
        let nombre = p
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        !self.prefijo.is_empty() && nombre.starts_with(&self.prefijo)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HORA: (u16, u16, u16, u16, u16, u16) = (2026, 11, 27, 8, 5, 3);

    #[test]
    fn nombres_de_archivo() {
        assert_eq!(
            nombre_con(Some("Astro Bot"), HORA, "mp4"),
            "Astro Bot 2026-11-27 08-05-03.mp4"
        );
        assert_eq!(nombre_con(None, HORA, "mkv"), "PS5 2026-11-27 08-05-03.mkv");
        assert_eq!(
            limpiar_nombre("Marvel's Spider-Man 2: Edición <Deluxe>?"),
            "Marvel's Spider-Man 2 Edición Deluxe"
        );
        assert_eq!(limpiar_nombre("  ...  "), "PS5");
        assert_eq!(limpiar_nombre("Juego."), "Juego");
        assert_eq!(limpiar_nombre(&"x".repeat(200)).len(), 80);
        // Extra: sin juego, la consola que llega por la capturadora.
        assert_eq!(limpiar_con("", "Xbox"), "Xbox");
        assert_eq!(limpiar_con(" Astro Bot ", "Xbox"), "Astro Bot");
    }

    #[test]
    fn formatos_de_nombre() {
        let d = Datos {
            juego: Some("Astro Bot"),
            consola: "PS5",
            fecha: HORA,
            segundos: Some(45),
        };
        let con = |p: &str| nombre_con_plantilla(p, &d, "mp4");
        // The ready-made ones.
        assert_eq!(con(PLANTILLAS[0]), "Astro Bot 2026-11-27 08-05-03.mp4");
        assert_eq!(con(PLANTILLAS[1]), "2026-11-27 08-05-03 Astro Bot.mp4");
        assert_eq!(con(PLANTILLAS[2]), "Astro Bot (PS5) 2026-11-27 08-05-03.mp4");
        assert_eq!(con(PLANTILLAS[3]), "Astro Bot_20261127080503.mp4");
        // Every variable, in any case, and words that are not variables stay.
        assert_eq!(
            con("{Year}.{MONTH}.{day} {hour}h{minute}m{second}s {duration} {console} {juego}"),
            "2026.11.27 08h05m03s 45s PS5 {juego}.mp4"
        );
        assert_eq!(con("clip {game"), "clip {game.mp4");
        // Without a game: the console; without a duration: nothing.
        let sin = Datos { juego: None, segundos: None, ..d };
        assert_eq!(
            nombre_con_plantilla("{game} {duration}", &sin, "mkv"),
            "PS5.mkv"
        );
        // A blank format, or one that leaves nothing, is the default one.
        assert_eq!(con("  "), "Astro Bot 2026-11-27 08-05-03.mp4");
        assert_eq!(con("{duration}"), "45s.mp4");
        assert_eq!(
            nombre_con_plantilla("{duration}", &sin, "mp4"),
            "PS5 2026-11-27 08-05-03.mp4"
        );
        // Safe as a file name: no separators or reserved characters, no trailing dot, no
        // reserved Windows name, and not too long.
        assert_eq!(con("{game}/{date}: «{time}»?.."), "Astro Bot 2026-11-27 «08-05-03».mp4");
        assert_eq!(con("con"), "_con.mp4");
        assert_eq!(con("NUL.{game}"), "_NUL.Astro Bot.mp4");
        assert_eq!(con(&"x".repeat(400)).chars().count(), 150 + ".mp4".len());
        assert_eq!(con("{game}"), "Astro Bot.mp4");
    }

    #[test]
    fn a_donde_va_el_clip() {
        // Rutas armadas con `join`: valen igual en Windows y en Linux.
        let grabaciones = std::env::temp_dir().join("Vídeos de prueba");
        let clip = grabaciones.join("Replay 2026-11-27 08-05-03.mkv");
        let nada = Opciones::default();
        assert_eq!(destino_a(&clip, &nada, Some("Astro Bot"), None, HORA), None);
        let renombrar = Opciones {
            nombre_con_juego: true,
            ..Opciones::default()
        };
        // Conserva el contenedor que eligió OBS.
        assert_eq!(
            destino_a(&clip, &renombrar, Some("Astro Bot"), None, HORA),
            Some(grabaciones.join("Astro Bot 2026-11-27 08-05-03.mkv"))
        );
        // With a format of your own.
        let fecha_primero = Opciones {
            nombre_con_juego: true,
            plantilla: "{date} {time} {game} {duration}".into(),
            ..Opciones::default()
        };
        assert_eq!(
            destino_a(&clip, &fecha_primero, Some("Astro Bot"), Some(30), HORA),
            Some(grabaciones.join("2026-11-27 08-05-03 Astro Bot 30s.mkv"))
        );
        let otra = std::env::temp_dir().join("Mis clips 🎮");
        let mover = Opciones {
            carpeta: Some(otra.clone()),
            ..Opciones::default()
        };
        assert_eq!(
            destino_a(&clip, &mover, None, None, HORA),
            Some(otra.join("Replay 2026-11-27 08-05-03.mkv"))
        );
    }

    #[test]
    fn la_lista_aguanta_discos_que_ya_no_estan() {
        let dir = carpeta_de_prueba("lista");
        let sigue = dir.join("Clip con espacios y tildes ñ.mp4");
        std::fs::write(&sigue, b"x").unwrap();
        let borrado = dir.join("borrado.mp4");
        // Un disco (o carpeta de red) que no está conectado ahora: no se puede saber si se
        // borró, así que la entrada se queda.
        let desconectado = dir.join("no-montado").join("clip.mp4");
        let texto = format!(
            "{}\n\n{}\r\n{}\nrelativa.mp4\n{}\n",
            sigue.display(),
            borrado.display(),
            desconectado.display(),
            sigue.display()
        );
        assert_eq!(
            lista_sin_borrados(&texto),
            format!("{}\n{}\n", sigue.display(), desconectado.display())
        );
        // Basura o un archivo vacío no rompen nada.
        assert_eq!(lista_sin_borrados(""), "");
        assert_eq!(lista_sin_borrados("\u{0}\n:\n"), "");
        assert!(caducados("\u{0}\n:::\n", 1, SystemTime::now()).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reconoce_clips_sin_suponer_el_nombre() {
        let dir = std::env::temp_dir().join("grabaciones");
        let movido = dir.join("Astro Bot 2026-11-27 08-05-03.mp4");
        let r = Reconocer::con("Repetición", &format!("{}\n", movido.display()));
        // Con el prefijo del perfil de OBS (cualquier idioma, sin distinguir mayúsculas).
        assert!(r.es_clip(&dir.join("repetición 2026-11-27 08-00-00.mkv")));
        // Uno que Axolot movió o renombró: está en la lista.
        assert!(r.es_clip(&movido));
        // La grabación completa, con el formato de fábrica de OBS, no.
        assert!(!r.es_clip(&dir.join("2026-11-27 08-00-00.mp4")));
        // Sin prefijo en el perfil solo cuentan los de la lista.
        let sin = Reconocer::con("", "");
        assert!(!sin.es_clip(&dir.join("Replay 1.mp4")));
        assert!(Reconocer::con(crate::obs::PREFIJO_CLIPS, "").es_clip(&dir.join("Replay 1.mp4")));
        for v in ["a.MP4", "a.mkv", "a.mov", "a.flv", "a.ts", "a.m4v"] {
            assert!(es_video(Path::new(v)), "{v}");
        }
        for v in ["a.txt", "a.srt", "a", "a.m3u8"] {
            assert!(!es_video(Path::new(v)), "{v}");
        }
    }

    #[test]
    fn si_no_se_puede_mover_el_clip_no_se_pierde() {
        let dir = carpeta_de_prueba("mover");
        let clip = dir.join("Replay 1.mp4");
        std::fs::write(&clip, b"x").unwrap();
        // La «carpeta» elegida es un archivo: no se puede crear ni escribir dentro.
        let ocupado = dir.join("no-es-carpeta");
        std::fs::write(&ocupado, b"y").unwrap();
        let quedo = colocar_con(&clip, &ocupado.join("Replay 1.mp4"), 2, Duration::ZERO);
        assert_eq!(quedo, clip);
        assert_eq!(std::fs::read(&clip).unwrap(), b"x");
        // El original ya no existe (lo borró el usuario): tampoco revienta.
        let falta = dir.join("no-existe.mp4");
        assert_eq!(
            colocar_con(&falta, &dir.join("sub").join("a.mp4"), 2, Duration::ZERO),
            falta
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sonidos_validos() {
        // Burbuja es el de entrada (lo eligió él).
        assert_eq!(Sonido::de(""), Sonido::Burbuja);
        assert_eq!(Sonido::de("destello"), Sonido::Destello);
        assert_eq!(Sonido::de(" propio "), Sonido::Propio);
        assert_eq!(Sonido::de("raro"), Sonido::Burbuja);
        for s in Sonido::TODOS {
            let w = s.incluido();
            assert!(es_wav(w), "{} no es WAV", s.id());
            assert!(w.len() < 200_000, "{} pesa demasiado", s.id());
        }
        assert_eq!(Sonido::Propio.incluido(), BURBUJA);
        assert!(!es_wav(b"ID3\x04\0\0\0\0\0\0\0\0"));
        assert!(!es_wav(b"RIFF"));
    }

    fn carpeta_de_prueba(nombre: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("axolot-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn sonido_propio_sin_ffmpeg() {
        let dir = carpeta_de_prueba("sonido");
        let destino = dir.join("datos").join("sonido-clip.wav");
        // Un WAV chico se copia tal cual (y crea la carpeta).
        let wav = dir.join("mio.wav");
        std::fs::write(&wav, CRISTAL).unwrap();
        preparar(&wav, &destino, None).unwrap();
        assert_eq!(std::fs::read(&destino).unwrap(), CRISTAL);
        // Sin ffmpeg: un MP3 no se puede y el sonido de antes sigue.
        let mp3 = dir.join("mio.mp3");
        std::fs::write(&mp3, b"ID3\x04\0\0\0\0\0\0 no es un wav").unwrap();
        assert_eq!(preparar(&mp3, &destino, None), Err(ErrorSonido::SinFfmpeg));
        // Ni un WAV de más de 5 MB.
        let grande = dir.join("grande.wav");
        let mut g = CRISTAL.to_vec();
        g.resize(WAV_MAX as usize + 1, 0);
        std::fs::write(&grande, g).unwrap();
        assert_eq!(preparar(&grande, &destino, None), Err(ErrorSonido::Grande));
        assert_eq!(std::fs::read(&destino).unwrap(), CRISTAL);
        // Uno que no existe.
        assert!(matches!(
            preparar(&dir.join("no.wav"), &destino, None),
            Err(ErrorSonido::Archivo(_))
        ));
        // No quedan temporales.
        let sobras: Vec<_> = std::fs::read_dir(dir.join("datos")).unwrap().collect();
        assert_eq!(sobras.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "necesita ffmpeg (ShareX, File Converter o el PATH)"]
    fn sonido_propio_con_ffmpeg() {
        let ffmpeg = crate::vertical::ffmpeg().expect("sin ffmpeg");
        let dir = carpeta_de_prueba("sonido-ffmpeg");
        let destino = dir.join("sonido-clip.wav");
        // Un MP3 de verdad (hecho con el mismo ffmpeg) se convierte a WAV.
        let wav = dir.join("origen.wav");
        std::fs::write(&wav, BURBUJA).unwrap();
        let mp3 = dir.join("origen.mp3");
        let ok = std::process::Command::new(&ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
            .arg(&wav)
            .arg(&mp3)
            .status()
            .unwrap();
        assert!(ok.success());
        preparar(&mp3, &destino, Some(&ffmpeg)).unwrap();
        let hecho = std::fs::read(&destino).unwrap();
        assert!(es_wav(&hecho));
        // Un WAV largo se recorta a 5 s: 48 000 × 2 canales × 2 bytes × 5 s + cabecera.
        let largo = dir.join("largo.wav");
        let ok = std::process::Command::new(&ffmpeg)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
            ])
            .arg("sine=frequency=440:duration=40")
            .args(["-ac", "2", "-ar", "48000", "-c:a", "pcm_s16le"])
            .arg(&largo)
            .status()
            .unwrap();
        assert!(ok.success());
        assert!(std::fs::metadata(&largo).unwrap().len() > WAV_MAX);
        preparar(&largo, &destino, Some(&ffmpeg)).unwrap();
        let tam = std::fs::metadata(&destino).unwrap().len();
        assert!((960_000..1_000_000).contains(&tam), "pesa {tam}");
        // Algo que no es audio: error y el de antes sigue.
        let texto = dir.join("nota.txt");
        std::fs::write(&texto, "hola").unwrap();
        assert_eq!(
            preparar(&texto, &destino, Some(&ffmpeg)),
            Err(ErrorSonido::NoEsAudio)
        );
        assert_eq!(std::fs::metadata(&destino).unwrap().len(), tam);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn caducados_y_mover() {
        let dir = std::env::temp_dir().join(format!("axolot-clips-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let clip = dir.join("Clip.mp4");
        std::fs::write(&clip, b"x").unwrap();
        // Recién hecho: no caduca. Sin días: nunca.
        let texto = format!("{}\n", clip.display());
        assert!(caducados(&texto, 1, SystemTime::now()).is_empty());
        assert!(caducados(
            &texto,
            0,
            SystemTime::now() + Duration::from_secs(9 * 86_400)
        )
        .is_empty());
        assert_eq!(
            caducados(
                &texto,
                1,
                SystemTime::now() + Duration::from_secs(2 * 86_400)
            ),
            vec![clip.clone()]
        );
        // Mover sin pisar: el segundo queda « (2)».
        let destino = dir.join("sub").join("Juego.mp4");
        assert_eq!(colocar(&clip, &destino), destino);
        let otro = dir.join("Otro.mp4");
        std::fs::write(&otro, b"y").unwrap();
        assert_eq!(
            colocar(&otro, &destino),
            dir.join("sub").join("Juego (2).mp4")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
