// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Extra: lo que pasa con cada clip guardado (Ajustes → Extras → Grabación).
//!
//! - Un sonido corto al guardarlo (tres a elegir, hechos con SoundCraft; ver
//!   `assets/sonidos/LEEME.md`).
//! - Moverlo a la carpeta de clips elegida.
//! - Nombrarlo con el juego y la fecha (`Astro Bot 2026-11-27 18-30-05.mp4`).
//! - Mandar a la Papelera los clips de Axolot con más de N días.
//!
//! Todo apagado de entrada. Los ajustes se leen en el momento de guardar cada clip, así
//! que vale lo último que elegiste (también en el visor de capturadora).

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

/// Sonidos para el clip guardado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sonido {
    Destello,
    Burbuja,
    Cristal,
}

const DESTELLO: &[u8] = include_bytes!("../assets/sonidos/clip-destello.wav");
const BURBUJA: &[u8] = include_bytes!("../assets/sonidos/clip-burbuja.wav");
const CRISTAL: &[u8] = include_bytes!("../assets/sonidos/clip-cristal.wav");

impl Sonido {
    pub const TODOS: [Sonido; 3] = [Sonido::Destello, Sonido::Burbuja, Sonido::Cristal];

    /// Lo que se guarda en los ajustes.
    pub fn id(self) -> &'static str {
        match self {
            Sonido::Destello => "destello",
            Sonido::Burbuja => "burbuja",
            Sonido::Cristal => "cristal",
        }
    }

    /// Clave de traducción del nombre.
    pub fn clave_nombre(self) -> &'static str {
        match self {
            Sonido::Destello => "settings.extras.clip_sound_flash",
            Sonido::Burbuja => "settings.extras.clip_sound_bubble",
            Sonido::Cristal => "settings.extras.clip_sound_crystal",
        }
    }

    /// El de los ajustes (Destello si está vacío o es desconocido).
    pub fn de(id: &str) -> Sonido {
        Sonido::TODOS
            .into_iter()
            .find(|s| s.id() == id.trim())
            .unwrap_or(Sonido::Destello)
    }

    fn wav(self) -> &'static [u8] {
        match self {
            Sonido::Destello => DESTELLO,
            Sonido::Burbuja => BURBUJA,
            Sonido::Cristal => CRISTAL,
        }
    }

    /// Lo suena sin esperar (por el dispositivo de sonido de Windows).
    pub fn sonar(self) {
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::HMODULE;
        use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
        let datos = self.wav();
        // SAFETY: con SND_MEMORY el primer argumento apunta a un WAV en memoria; es estático,
        // así que sigue vivo mientras suena (SND_ASYNC).
        let ok = unsafe {
            PlaySoundW(
                PCWSTR(datos.as_ptr().cast()),
                HMODULE::default(),
                SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
            )
        };
        if !ok.as_bool() {
            tracing::warn!("plus: no se pudo sonar el aviso del clip");
        }
    }
}

/// Las opciones de clips de los ajustes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Opciones {
    pub sonido: Option<Sonido>,
    pub carpeta: Option<PathBuf>,
    pub nombre_con_juego: bool,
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

/// Un nombre de juego que sirve como nombre de archivo en Windows.
pub fn limpiar_nombre(juego: &str) -> String {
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
        "PS5".to_owned()
    } else {
        limpio
    }
}

/// `Juego 2026-11-27 18-30-05.ext` (o `PS5 …` sin juego).
pub fn nombre_con(juego: Option<&str>, f: (u16, u16, u16, u16, u16, u16), ext: &str) -> String {
    let (anio, mes, dia, h, m, s) = f;
    let juego = limpiar_nombre(juego.unwrap_or(""));
    let ext = if ext.is_empty() {
        String::new()
    } else {
        format!(".{ext}")
    };
    format!("{juego} {anio:04}-{mes:02}-{dia:02} {h:02}-{m:02}-{s:02}{ext}")
}

fn ahora_local() -> (u16, u16, u16, u16, u16, u16) {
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

/// Dónde debería quedar el clip según las opciones (`None` = donde lo dejó OBS).
pub fn destino(clip: &Path, o: &Opciones, juego: Option<&str>) -> Option<PathBuf> {
    destino_a(clip, o, juego, ahora_local())
}

fn destino_a(
    clip: &Path,
    o: &Opciones,
    juego: Option<&str>,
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
        nombre_con(juego, hora, &ext)
    } else {
        clip.file_name()?.to_string_lossy().into_owned()
    };
    Some(carpeta.join(nombre))
}

/// Mueve el clip a `destino` (reintenta mientras OBS lo tenga abierto; entre discos copia y
/// borra). Devuelve dónde quedó.
pub fn colocar(clip: &Path, destino: &Path) -> PathBuf {
    if clip == destino {
        return clip.to_path_buf();
    }
    if let Some(c) = destino.parent() {
        if let Err(e) = std::fs::create_dir_all(c) {
            tracing::warn!("plus: no se pudo crear {}: {e}", c.display());
            return clip.to_path_buf();
        }
    }
    let destino = ruta_libre(destino.to_path_buf());
    for _ in 0..5 {
        if std::fs::rename(clip, &destino).is_ok() {
            tracing::info!("plus: clip movido a {}", destino.display());
            return destino;
        }
        // Otro disco: copiar y borrar el original.
        if std::fs::copy(clip, &destino).is_ok() {
            let _ = std::fs::remove_file(clip);
            tracing::info!("plus: clip copiado a {}", destino.display());
            return destino;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    tracing::warn!("plus: no se pudo mover el clip {}", clip.display());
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
        tracing::info!("plus: {} clips viejos a la Papelera", viejos.len());
        guardar_lista_sin_borrados(&texto);
        return Ok((viejos.len(), bytes));
    }
    guardar_lista_sin_borrados(&texto);
    Ok((0, 0))
}

/// La lista se queda solo con los clips que siguen existiendo.
fn guardar_lista_sin_borrados(texto: &str) {
    let quedan: String = texto
        .lines()
        .filter(|l| Path::new(l.trim()).is_file())
        .map(|l| format!("{}\n", l.trim()))
        .collect();
    if quedan != texto {
        let _ = std::fs::write(lista(), quedan);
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
    }

    #[test]
    fn a_donde_va_el_clip() {
        let clip = Path::new(r"C:\Videos\Clip AV1_2026.mp4");
        let nada = Opciones::default();
        assert_eq!(destino_a(clip, &nada, Some("Astro Bot"), HORA), None);
        let renombrar = Opciones {
            nombre_con_juego: true,
            ..Opciones::default()
        };
        assert_eq!(
            destino_a(clip, &renombrar, Some("Astro Bot"), HORA),
            Some(PathBuf::from(
                r"C:\Videos\Astro Bot 2026-11-27 08-05-03.mp4"
            ))
        );
        let mover = Opciones {
            carpeta: Some(PathBuf::from(r"D:\Clips")),
            ..Opciones::default()
        };
        assert_eq!(
            destino_a(clip, &mover, None, HORA),
            Some(PathBuf::from(r"D:\Clips\Clip AV1_2026.mp4"))
        );
    }

    #[test]
    fn sonidos_validos() {
        assert_eq!(Sonido::de(""), Sonido::Destello);
        assert_eq!(Sonido::de("burbuja"), Sonido::Burbuja);
        assert_eq!(Sonido::de("raro"), Sonido::Destello);
        for s in Sonido::TODOS {
            let w = s.wav();
            assert_eq!(&w[..4], b"RIFF");
            assert_eq!(&w[8..12], b"WAVE");
            assert!(w.len() < 200_000, "{} pesa demasiado", s.id());
        }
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
