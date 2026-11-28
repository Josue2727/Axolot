// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Revisión de cada candidato: whisper sobre ±30 s del micrófono y de las voces de Discord
//! (solo si esa pista tiene sonido ahí), palabras que delatan un buen momento (risas, gritos,
//! sorpresa, groserías) y una hoja de contacto de 12 fotogramas para ver qué pasa.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::puntuacion::{self, Candidato, Partida};
use super::senales;
use super::{hms, Opciones, Registro};
use crate::subtitulos::{self, Whisper};
use crate::vertical::SinVentana;

/// Segundos de audio que se transcriben a cada lado del pico.
pub const MARGEN: f64 = 30.0;

/// Una línea de subtítulos (segundos).
#[derive(Debug, Clone, PartialEq)]
pub struct Linea {
    pub inicio: f64,
    pub fin: f64,
    pub texto: String,
}

fn leer_tiempo_srt(t: &str) -> Option<f64> {
    let (hms, ms) = t.trim().split_once(',')?;
    Some(super::leer_hms(hms)? + ms.parse::<f64>().ok()? / 1000.0)
}

fn tiempo_srt(s: f64) -> String {
    let ms = (s.max(0.0) * 1000.0).round() as u64;
    format!(
        "{:02}:{:02}:{:02},{:03}",
        ms / 3_600_000,
        (ms / 60_000) % 60,
        (ms / 1000) % 60,
        ms % 1000
    )
}

pub fn leer_srt(srt: &str) -> Vec<Linea> {
    let mut v = Vec::new();
    for bloque in srt.replace("\r\n", "\n").split("\n\n") {
        let mut l = bloque.lines().filter(|l| !l.trim().is_empty());
        let (Some(_), Some(t)) = (l.next(), l.next()) else {
            continue;
        };
        let Some((a, b)) = t.split_once("-->") else {
            continue;
        };
        let (Some(inicio), Some(fin)) = (leer_tiempo_srt(a), leer_tiempo_srt(b)) else {
            continue;
        };
        let texto = l.map(str::trim).collect::<Vec<_>>().join("\n");
        if !texto.is_empty() {
            v.push(Linea { inicio, fin, texto });
        }
    }
    v
}

pub fn escribir_srt(lineas: &[Linea]) -> String {
    lineas
        .iter()
        .enumerate()
        .map(|(i, l)| {
            format!(
                "{}\n{} --> {}\n{}\n\n",
                i + 1,
                tiempo_srt(l.inicio),
                tiempo_srt(l.fin),
                l.texto
            )
        })
        .collect()
}

/// Junta las líneas de dos pistas por orden de aparición.
pub fn juntar(a: Vec<Linea>, b: Vec<Linea>) -> Vec<Linea> {
    let mut v: Vec<Linea> = a.into_iter().chain(b).collect();
    v.sort_by(|x, y| x.inicio.total_cmp(&y.inicio));
    v
}

/// Quita tildes y pasa a minúsculas para buscar palabras.
pub fn normalizar(t: &str) -> String {
    t.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'ä' => 'a',
            'é' | 'è' | 'ë' => 'e',
            'í' | 'ì' | 'ï' => 'i',
            'ó' | 'ò' | 'ö' => 'o',
            'ú' | 'ù' | 'ü' => 'u',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect()
}

const SORPRESA: [&str; 26] = [
    "que fue eso",
    "que es eso",
    "que paso",
    "no puede ser",
    "no mames",
    "no manches",
    "no jodas",
    "dios mio",
    "madre mia",
    "en serio",
    "que demonios",
    "que diablos",
    "viste eso",
    "mira eso",
    "increible",
    "wow",
    "guau",
    "ay no",
    "no no no",
    "noo",
    "que onda",
    "que pedo",
    "que rayos",
    "que carajo",
    "vamos",
    "corre",
];

const GROSERIAS: [&str; 24] = [
    "puta",
    "puto",
    "mierda",
    "verga",
    "chinga",
    "chingad",
    "pendej",
    "cabron",
    "joder",
    "jodido",
    "cono",
    "carajo",
    "culer",
    "maldit",
    "cerote",
    "hijueputa",
    "hijo de",
    "pinche",
    "marica",
    "boludo",
    "pelotudo",
    "huevon",
    "weon",
    "gonorrea",
];

/// Risas (`jaja`, `jeje`, «risas»), sorpresa y groserías encontradas, y los puntos extra.
pub fn palabras_clave(texto: &str) -> (Vec<String>, f64) {
    let n = normalizar(texto);
    let palabras: Vec<&str> = n.split_whitespace().collect();
    let mut encontradas = Vec::new();
    let mut extra = 0.0;
    let risa = |w: &str| {
        (w.len() >= 4 && (w.starts_with("jaj") || w.starts_with("jej") || w.starts_with("jij")))
            || w == "risas"
            || w == "jajaja"
    };
    let risas = palabras.iter().filter(|w| risa(w)).count()
        + palabras
            .windows(2)
            .filter(|w| w[0] == "ja" && w[1] == "ja")
            .count();
    if risas > 0 {
        encontradas.push(format!("risas ×{risas}"));
        extra += 1.5_f64.min(0.6 * risas as f64);
    }
    let con_espacios = format!(" {} ", palabras.join(" "));
    let sorpresa: Vec<&str> = SORPRESA
        .iter()
        .copied()
        .filter(|s| con_espacios.contains(&format!(" {s} ")))
        .collect();
    if !sorpresa.is_empty() {
        encontradas.push(format!("sorpresa: {}", sorpresa.join(", ")));
        extra += 0.5 * sorpresa.len().min(3) as f64;
    }
    let groserias: Vec<&str> = GROSERIAS
        .iter()
        .copied()
        .filter(|g| palabras.iter().any(|w| w.starts_with(g)) || con_espacios.contains(g))
        .collect();
    if !groserias.is_empty() {
        encontradas.push(format!("groserías: {}", groserias.join(", ")));
        extra += 0.4 * groserias.len().min(3) as f64;
    }
    let gritos = texto.matches('!').count();
    if gritos >= 2 {
        encontradas.push(format!("¡! ×{gritos}"));
        extra += 0.3;
    }
    (encontradas, extra)
}

/// Con qué lee la GPU la grabación: D3D11VA en Windows (cualquier fabricante); fuera de
/// Windows, lo que ffmpeg encuentre (VAAPI, VDPAU o CUDA).
pub const HWACCEL: &str = if cfg!(windows) { "d3d11va" } else { "auto" };

/// `-hwaccel` (y el decodificador nativo si es AV1) para leer la grabación.
pub fn entrada_gpu(info: &str) -> Vec<&'static str> {
    if info.lines().any(|l| l.contains(": Video: av1")) {
        vec!["-hwaccel", HWACCEL, "-c:v", "av1"]
    } else {
        vec!["-hwaccel", HWACCEL]
    }
}

/// Audio de un tramo de una pista: mono, 16 kHz, 16 bits, por tubería (sin archivo).
pub fn audio_tramo(
    ff: &Path,
    video: &Path,
    pista: usize,
    inicio: f64,
    dur: f64,
) -> Result<Vec<i16>, String> {
    let o = Command::new(ff)
        .args(["-hide_banner", "-nostdin", "-loglevel", "error", "-ss"])
        .arg(format!("{inicio:.3}"))
        .arg("-t")
        .arg(format!("{dur:.3}"))
        .arg("-i")
        .arg(video)
        .args(["-map", &format!("0:a:{pista}")])
        .args(["-ac", "1", "-ar", "16000", "-f", "s16le", "pipe:1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags_sin_ventana()
        .output()
        .map_err(|e| format!("ffmpeg: {e}"))?;
    if !o.status.success() {
        return Err("could not extract the audio".into());
    }
    Ok(o.stdout
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&b| i16::from_le_bytes(b))
        .collect())
}

/// Umbral de voz por bloque de 100 ms (dBFS).
const VOZ_BLOQUE_DB: f64 = -36.0;

/// Trozos con voz `(inicio, fin)` en segundos: bloques de 100 ms por encima del umbral,
/// unidos si los separa menos de 0,7 s, con un margen a cada lado.
pub fn trozos_de_voz(m: &[i16], hz: usize) -> Vec<(f64, f64)> {
    let bloque = (hz / 10).max(1);
    let total = m.len() as f64 / hz as f64;
    let mut corridas: Vec<(f64, f64)> = Vec::new();
    for (k, b) in m.chunks(bloque).enumerate() {
        let e = b.iter().map(|&x| f64::from(x) * f64::from(x)).sum::<f64>() / b.len() as f64;
        let db = 10.0 * (e.max(1e-9) / (32768.0 * 32768.0)).log10();
        if db < VOZ_BLOQUE_DB {
            continue;
        }
        let (a, z) = (k as f64 * 0.1, (k + 1) as f64 * 0.1);
        match corridas.last_mut() {
            Some(c) if a - c.1 < 0.7 => c.1 = z,
            _ => corridas.push((a, z)),
        }
    }
    corridas
        .into_iter()
        .filter(|(a, z)| z - a >= 0.2)
        .map(|(a, z)| ((a - 0.3).max(0.0), (z + 0.4).min(total)))
        .collect()
}

/// WAV PCM mono de 16 bits.
pub fn wav(m: &[i16], hz: u32) -> Vec<u8> {
    let datos = (m.len() * 2) as u32;
    let mut v = Vec::with_capacity(44 + m.len() * 2);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + datos).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&hz.to_le_bytes());
    v.extend_from_slice(&(hz * 2).to_le_bytes());
    v.extend_from_slice(&2u16.to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&datos.to_le_bytes());
    for x in m {
        v.extend_from_slice(&x.to_le_bytes());
    }
    v
}

/// Palabras corrientes del inglés que no existen sueltas en español (tras [`normalizar`],
/// «don't» queda «don t»).
const INGLES: [&str; 62] = [
    "the", "you", "your", "what", "don", "t", "s", "m", "ll", "re", "ve", "she", "please", "god",
    "we", "going", "gonna", "wanna", "is", "are", "this", "that", "with", "my", "look", "it",
    "just", "get", "got", "they", "there", "here", "was", "were", "did", "and", "of", "to", "for",
    "be", "yeah", "fuck", "shit", "right", "out", "now", "know", "think", "want", "need", "can",
    "will", "would", "him", "her", "them", "about", "why", "how", "where", "when", "who",
];

/// ¿Un trozo transcrito que no es tuyo? Diálogo del juego en inglés que el micrófono capta
/// de los parlantes, o el «Gracias» que whisper se inventa en ruidos cortos.
pub fn trozo_ajeno(lineas: &[Linea]) -> bool {
    let texto = normalizar(
        &lineas
            .iter()
            .map(|l| l.texto.as_str())
            .collect::<Vec<_>>()
            .join(" "),
    );
    let palabras: Vec<&str> = texto.split_whitespace().collect();
    let ingles = palabras.iter().filter(|p| INGLES.contains(p)).count();
    palabras == ["gracias"] || (ingles >= 2 && ingles * 2 >= palabras.len())
}

/// Whisper sin VAD sobre un `.wav` → líneas limpias.
fn whisper_wav(w: &Whisper, wav: &Path, base: &Path) -> Result<Vec<Linea>, String> {
    let srt = base.with_extension("srt");
    // Extra: el modelo, los hilos y GPU o procesador los pone `correr`.
    let mut args: Vec<&std::ffi::OsStr> = ["-l", "es", "-ml", "24", "-sow", "-osrt", "-np", "-of"]
        .map(std::ffi::OsStr::new)
        .into();
    args.extend([base.as_os_str(), "-f".as_ref(), wav.as_os_str()]);
    let ok = w.correr(&args)?;
    let texto = std::fs::read_to_string(&srt).unwrap_or_default();
    let _ = std::fs::remove_file(&srt);
    if !ok {
        return Err("whisper could not transcribe".into());
    }
    Ok(leer_srt(&subtitulos::limpiar_srt(&texto)))
}

/// Envolvente en dB por bloques de 50 ms.
fn envolvente(m: &[i16], hz: usize) -> Vec<f64> {
    m.chunks((hz / 20).max(1))
        .map(|b| {
            let e = b.iter().map(|&x| f64::from(x) * f64::from(x)).sum::<f64>() / b.len() as f64;
            senales::db_envolvente(e / (32768.0 * 32768.0))
        })
        .collect()
}

/// Cuánto se parece el micrófono al juego en un tramo (con hasta ±400 ms de desfase):
/// cerca de 1 si lo que se oye en el micrófono es el juego saliendo por los parlantes;
/// cerca de 0 si es una voz que el juego no tiene.
pub fn parecido(micro: &[i16], juego: &[i16], hz: usize) -> f64 {
    senales::parecido(&envolvente(micro, hz), &envolvente(juego, hz), 8)
}

/// Desde este parecido, el trozo es el juego oído por el micrófono (más alto que
/// [`senales::ECO`]: un trozo corto tiene pocos puntos y se parece más por casualidad).
const ES_EL_JUEGO: f64 = 0.7;

/// Transcripción para subtítulos: trozo a trozo donde hay voz, así los tiempos son exactos
/// y whisper no se inventa frases en los silencios. Descarta los trozos que son el juego
/// oído por el micrófono (si hay pista del juego) o que no suenan a ti ([`trozo_ajeno`]).
/// Escribe `<base>.srt` (tiempos desde `inicio`) y `<base> trozos.txt` con lo que se
/// descartó y por qué. `Ok(None)` si no se dijo nada.
#[allow(clippy::too_many_arguments)]
pub fn transcribir_por_trozos(
    ff: &Path,
    w: &Whisper,
    video: &Path,
    pista: usize,
    juego: Option<usize>,
    inicio: f64,
    dur: f64,
    base: &Path,
) -> Result<Option<Vec<Linea>>, String> {
    const HZ: usize = 16_000;
    let m = audio_tramo(ff, video, pista, inicio, dur)?;
    let j = match juego {
        Some(p) if p != pista => audio_tramo(ff, video, p, inicio, dur).ok(),
        _ => None,
    };
    let nombre = base.file_name().unwrap_or_default().to_string_lossy();
    let mut informe = String::new();
    let mut todas = Vec::new();
    for (k, (a, z)) in trozos_de_voz(&m, HZ).into_iter().enumerate() {
        let (i, f) = (
            (a * HZ as f64) as usize,
            ((z * HZ as f64) as usize).min(m.len()),
        );
        let p = j
            .as_ref()
            .map(|j| parecido(&m[i..f], &j[i.min(j.len())..f.min(j.len())], HZ));
        let b = base.with_file_name(format!("{nombre} trozo {k}"));
        let ruta = b.with_extension("wav");
        std::fs::write(&ruta, wav(&m[i..f], HZ as u32)).map_err(|e| e.to_string())?;
        let r = whisper_wav(w, &ruta, &b);
        let _ = std::fs::remove_file(&ruta);
        let r = r?;
        let texto = r
            .iter()
            .map(|l| l.texto.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let motivo = if p.is_some_and(|p| p >= ES_EL_JUEGO) {
            Some("game audio")
        } else if trozo_ajeno(&r) {
            Some("English or hallucination")
        } else {
            None
        };
        informe.push_str(&format!(
            "{a:6.1}–{z:6.1}  game similarity {}  {}  {texto}\n",
            p.map_or("—".into(), |p| format!("{p:.2}")),
            motivo.unwrap_or("KEPT"),
        ));
        if motivo.is_some() {
            continue;
        }
        for mut l in r {
            l.inicio = (a + l.inicio).min(z);
            l.fin = (a + l.fin).clamp(l.inicio + 0.6, z.max(l.inicio + 0.6));
            todas.push(l);
        }
    }
    let _ = std::fs::write(base.with_file_name(format!("{nombre} trozos.txt")), informe);
    std::fs::write(base.with_extension("srt"), escribir_srt(&todas)).map_err(|e| e.to_string())?;
    Ok((!todas.is_empty()).then_some(todas))
}

/// Letra de los tiempos de la hoja: Arial Negrita en Windows (ffmpeg corre en la carpeta de
/// fuentes: así no hay que escapar la ruta dentro del filtro); fuera, la que dé fontconfig.
const LETRA: &str = if cfg!(windows) {
    "fontfile=arialbd.ttf"
} else {
    "font=Sans"
};

/// Argumentos de la hoja de contacto: `n` fotogramas cada `paso` s desde `inicio` en mosaico
/// 4 columnas, con el tiempo (`desfase` + tiempo del tramo) en cada uno.
#[allow(clippy::too_many_arguments)]
pub fn argumentos_hoja(
    entrada: &[&str],
    video: &Path,
    inicio: f64,
    paso: f64,
    n: usize,
    desfase: f64,
    ancho: u32,
    salida: &Path,
) -> Vec<std::ffi::OsString> {
    let mut v: Vec<std::ffi::OsString> = ["-hide_banner", "-nostdin", "-loglevel", "error", "-y"]
        .map(Into::into)
        .into();
    v.extend(entrada.iter().map(Into::into));
    v.extend(["-ss".into(), format!("{inicio:.3}").into()]);
    v.extend(["-t".into(), format!("{:.3}", paso * n as f64 + 0.5).into()]);
    v.push("-i".into());
    v.push(video.into());
    let alto = ancho * 9 / 16;
    let filas = n.div_ceil(4);
    let letra = ancho / 20;
    let vf = format!(
        "select='isnan(prev_selected_t)+gte(t-prev_selected_t,{paso:.3})',\
         scale={ancho}:{alto},\
         drawtext={LETRA}:text='%{{pts\\:hms\\:{desfase:.3}}}':x=8:y=8:\
         fontsize={letra}:fontcolor=white:box=1:boxcolor=black@0.6:boxborderw=4,\
         tile=4x{filas}:padding=4:color=black"
    );
    v.extend(["-vf".into(), vf.into()]);
    v.extend(["-frames:v", "1", "-q:v", "3"].map(Into::into));
    v.push(salida.into());
    v
}

/// Crea la hoja de contacto (ver [`LETRA`]).
#[allow(clippy::too_many_arguments)]
pub fn hoja(
    ff: &Path,
    entrada: &[&str],
    video: &Path,
    inicio: f64,
    paso: f64,
    n: usize,
    desfase: f64,
    ancho: u32,
    salida: &Path,
) -> Result<(), String> {
    let mut cmd = Command::new(ff);
    if cfg!(windows) {
        if let Some(w) = std::env::var_os("WINDIR") {
            cmd.current_dir(PathBuf::from(w).join("Fonts"));
        }
    }
    let o = cmd
        .args(argumentos_hoja(
            entrada, video, inicio, paso, n, desfase, ancho, salida,
        ))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .creation_flags_sin_ventana()
        .output()
        .map_err(|e| format!("ffmpeg: {e}"))?;
    if o.status.success() && salida.is_file() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&o.stderr)
            .lines()
            .rfind(|l| !l.trim().is_empty())
            .unwrap_or("ffmpeg failed")
            .to_owned())
    }
}

/// Carpeta de trabajo de un candidato (estable: no depende de su puesto).
pub fn carpeta_de(o: &Opciones, p: &Partida, c: &Candidato) -> PathBuf {
    o.trabajo
        .join("candidatos")
        .join(format!("{} {:05}", p.nombre(), c.pico as u64))
}

/// Texto de las líneas con la hora de la grabación delante.
pub fn texto_con_horas(lineas: &[Linea], desde: f64) -> String {
    lineas
        .iter()
        .map(|l| format!("[{}] {}", hms(desde + l.inicio), l.texto.replace('\n', " ")))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Transcribe y hace la hoja de cada candidato (con caché por carpeta), suma los puntos de
/// las palabras clave y reordena.
pub fn revisar(
    ff: &Path,
    partidas: &[Partida],
    cands: &mut [Candidato],
    o: &Opciones,
    reg: &mut Registro,
) -> Result<(), String> {
    let w = subtitulos::disponible();
    if w.is_none() {
        reg.decir("whisper is not installed: continuing without transcription");
    }
    let total = cands.len();
    for (k, c) in cands.iter_mut().enumerate() {
        let p = &partidas[c.partida];
        let dir = carpeta_de(o, p, c);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let info = super::info(ff, &p.video);
        let desde = (c.pico - MARGEN).max(0.0);
        let dur = (c.pico + MARGEN).min(p.senales.duracion) - desde;
        let mut textos = Vec::new();
        if let Some(w) = &w {
            let s = &p.senales;
            let (a, z) = (desde as usize, ((desde + dur) as usize).min(s.segundos()));
            let pistas = [
                ("micro", 2usize, s.micro.get(a..z).unwrap_or_default()),
                ("voces", 3, s.voces.get(a..z).unwrap_or_default()),
            ];
            for (nombre, pista, niveles) in pistas {
                let base = dir.join(nombre);
                let lineas = if base.with_extension("srt").is_file() {
                    leer_srt(
                        &std::fs::read_to_string(base.with_extension("srt")).unwrap_or_default(),
                    )
                } else if s.pistas > pista && puntuacion::tiene_sonido(niveles) {
                    let juego = (s.pistas > 2).then_some(1);
                    match transcribir_por_trozos(ff, w, &p.video, pista, juego, desde, dur, &base) {
                        Ok(l) => l.unwrap_or_default(),
                        Err(e) => {
                            reg.decir(&format!("  {nombre}: {e}"));
                            Vec::new()
                        }
                    }
                } else {
                    let _ = std::fs::write(base.with_extension("srt"), "");
                    Vec::new()
                };
                let t = texto_con_horas(&lineas, desde);
                textos.push(
                    lineas
                        .iter()
                        .map(|l| l.texto.as_str())
                        .collect::<Vec<_>>()
                        .join(" "),
                );
                if nombre == "micro" {
                    c.texto_micro = t;
                } else {
                    c.texto_voces = t;
                }
            }
        }
        let (palabras, extra) = palabras_clave(&textos.join(" "));
        c.palabras = palabras;
        c.extra = extra;
        let ruta_hoja = dir.join("hoja.jpg");
        if !ruta_hoja.is_file() {
            let inicio = (c.pico - 17.5).max(0.0);
            if let Err(e) = hoja(
                ff,
                &entrada_gpu(&info),
                &p.video,
                inicio,
                2.5,
                12,
                inicio,
                400,
                &ruta_hoja,
            ) {
                reg.decir(&format!("  contact sheet: {e}"));
            }
        }
        c.hoja = ruta_hoja.is_file().then_some(ruta_hoja);
        reg.decir(&format!(
            "candidate {}/{total}: {} {} → {} points {}",
            k + 1,
            p.nombre(),
            hms(c.pico),
            c.puntuacion(),
            c.palabras.join("; ")
        ));
    }
    cands.sort_by_key(|c| std::cmp::Reverse(c.puntuacion()));
    Ok(())
}

/// `candidatos.md` (para leer) y `candidatos.tsv` (para armar el plan).
pub fn escribir_informe(
    partidas: &[Partida],
    cands: &[Candidato],
    fallidas: &[(PathBuf, String)],
    o: &Opciones,
) -> Result<(), String> {
    let mut md = String::from("# Candidatos\n\n");
    let mut tsv = String::from("# n\tgrabación\tpico\tinicio\tfin\tpuntos\tmotivos\n");
    for (i, c) in cands.iter().enumerate() {
        let p = &partidas[c.partida];
        md.push_str(&format!(
            "## {}. {} {} — {} puntos\n\n- Ventana {}–{} · {}\n",
            i + 1,
            p.nombre(),
            hms(c.pico),
            c.puntuacion(),
            hms(c.inicio),
            hms(c.fin),
            c.motivos.join(", ")
        ));
        if let Some(clip) = &c.clip {
            md.push_str(&format!("- Ya existe: {clip}\n"));
        }
        if !c.palabras.is_empty() {
            md.push_str(&format!("- Palabras: {}\n", c.palabras.join("; ")));
        }
        if let Some(h) = &c.hoja {
            md.push_str(&format!("- Hoja: {}\n", h.display()));
        }
        for (quien, t) in [("Micro", &c.texto_micro), ("Discord", &c.texto_voces)] {
            if !t.is_empty() {
                md.push_str(&format!("\n{quien}:\n\n```\n{t}\n```\n"));
            }
        }
        md.push('\n');
        tsv.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            i + 1,
            p.video.display(),
            hms(c.pico),
            hms(c.inicio),
            hms(c.fin),
            c.puntuacion(),
            c.motivos.join(", ")
        ));
    }
    if !fallidas.is_empty() {
        md.push_str("## No se pudieron analizar\n\n");
        for (v, e) in fallidas {
            md.push_str(&format!("- {}: {e}\n", v.display()));
        }
    }
    std::fs::write(o.trabajo.join("candidatos.md"), md).map_err(|e| e.to_string())?;
    std::fs::write(o.trabajo.join("candidatos.tsv"), tsv).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srt_ida_y_vuelta_y_juntar() {
        let a = leer_srt("1\n00:00:01,500 --> 00:00:03,000\n¡No puede ser!\n\n2\n00:01:02,000 --> 00:01:04,250\nVamos\n");
        assert_eq!(a.len(), 2);
        assert_eq!((a[0].inicio, a[1].fin), (1.5, 64.25));
        let b = vec![Linea {
            inicio: 2.0,
            fin: 2.5,
            texto: "jaja".into(),
        }];
        let j = juntar(a.clone(), b);
        assert_eq!(j[1].texto, "jaja");
        let s = escribir_srt(&j);
        assert!(
            s.starts_with("1\n00:00:01,500 --> 00:00:03,000\n¡No puede ser!\n\n2\n00:00:02,000")
        );
        assert_eq!(leer_srt(&s), j);
        assert_eq!(texto_con_horas(&a[..1], 3600.0), "[1:00:02] ¡No puede ser!");
    }

    #[test]
    fn encuentra_risas_y_sorpresa() {
        let (p, e) = palabras_clave("¡Jajaja! ¿Qué fue eso? No mames, wey. ¡Puta madre!");
        assert!(p.iter().any(|x| x.starts_with("risas")), "{p:?}");
        assert!(p
            .iter()
            .any(|x| x.contains("que fue eso") && x.contains("no mames")));
        assert!(p.iter().any(|x| x.contains("puta")));
        assert!(e > 2.0);
        let (p, e) = palabras_clave("vamos a la tienda");
        assert_eq!(p, vec!["sorpresa: vamos".to_owned()]);
        assert!(e < 1.0);
        assert_eq!(palabras_clave("").1, 0.0);
        assert_eq!(normalizar("¡Qué PASÓ!"), " que paso ");
    }

    #[test]
    fn arma_la_hoja() {
        let a: Vec<String> = argumentos_hoja(
            &entrada_gpu("Stream #0:0: Video: av1 (Main)"),
            Path::new("g.mp4"),
            100.0,
            2.5,
            12,
            100.0,
            400,
            Path::new("h.jpg"),
        )
        .iter()
        .map(|x| x.to_string_lossy().into_owned())
        .collect();
        let j = a.join(" ");
        assert!(
            j.contains(&format!(
                "-hwaccel {HWACCEL} -c:v av1 -ss 100.000 -t 30.500 -i g.mp4"
            )),
            "{j}"
        );
        assert!(j.contains("gte(t-prev_selected_t,2.500)") && j.contains("tile=4x3"));
        assert!(j.contains("%{pts\\:hms\\:100.000}"));
        assert!(j.ends_with("-frames:v 1 -q:v 3 h.jpg"));
        assert_eq!(entrada_gpu("Video: h264"), vec!["-hwaccel", HWACCEL]);
    }

    #[test]
    fn descarta_el_juego_en_ingles_y_gracias() {
        let l = |t: &[&str]| -> Vec<Linea> {
            t.iter()
                .map(|x| Linea {
                    inicio: 0.0,
                    fin: 1.0,
                    texto: (*x).into(),
                })
                .collect()
        };
        assert!(trozo_ajeno(&l(&[
            "Please, God, don't look",
            "what he has."
        ])));
        assert!(trozo_ajeno(&l(&["¡Gracias!"])));
        assert!(trozo_ajeno(&l(&["No, we're going."])));
        assert!(!trozo_ajeno(&l(&["No, no, no, no, no."])));
        assert!(!trozo_ajeno(&l(&["¿Qué fue eso? Gracias a Dios"])));
        assert!(!trozo_ajeno(&l(&["Bro, ¿qué hace ese man?", "Está loco"])));
        assert!(!trozo_ajeno(&l(&["¿Has visto lo que he hecho?"])));
    }

    #[test]
    fn trozos_de_voz_y_wav() {
        const HZ: usize = 1000;
        // 10 s: voz (−12 dBFS) en 2–3 s y 3,4–4 s (se unen), golpe suelto de 0,1 s en 6 s
        // (se descarta) y voz en 8–9 s.
        let mut m = vec![0i16; 10 * HZ];
        let voz = |m: &mut Vec<i16>, a: f64, z: f64| {
            for (k, x) in m[(a * HZ as f64) as usize..(z * HZ as f64) as usize]
                .iter_mut()
                .enumerate()
            {
                *x = if k % 2 == 0 { 8000 } else { -8000 };
            }
        };
        voz(&mut m, 2.0, 3.0);
        voz(&mut m, 3.4, 4.0);
        voz(&mut m, 6.0, 6.1);
        voz(&mut m, 8.0, 9.0);
        let t = trozos_de_voz(&m, HZ);
        assert_eq!(t.len(), 2, "{t:?}");
        assert!(
            (t[0].0 - 1.7).abs() < 1e-6 && (t[0].1 - 4.4).abs() < 1e-6,
            "{t:?}"
        );
        assert!(
            (t[1].0 - 7.7).abs() < 1e-6 && (t[1].1 - 9.4).abs() < 1e-6,
            "{t:?}"
        );
        assert!(trozos_de_voz(&[0; 5000], HZ).is_empty());

        let w = wav(&[1, -2], 16_000);
        assert_eq!(w.len(), 48);
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(u32::from_le_bytes([w[4], w[5], w[6], w[7]]), 40);
        assert_eq!(u32::from_le_bytes([w[24], w[25], w[26], w[27]]), 16_000);
        assert_eq!(&w[44..], &[1, 0, 0xFE, 0xFF]);
    }
}
