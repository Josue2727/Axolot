// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Momentos para redes sacados de las partidas completas (`axolot --momentos`).
//!
//! 1. [`senales`]: en una sola lectura de cada grabación, el volumen segundo a segundo del
//!    juego, del micrófono y de las voces de Discord (audio por tubería, nada en disco) y, de
//!    los fotogramas clave decodificados por la GPU, cortes de escena, imagen quieta y negro.
//! 2. [`puntuacion`]: puntuación por ventana de ~30 s (gritos y risas, golpes del juego,
//!    cortes, marcas F9 y Reacción) y candidatos repartidos entre las partidas.
//! 3. [`revision`]: whisper sobre cada candidato (±30 s de micrófono y Discord) y hoja de
//!    contacto de 12 fotogramas → `candidatos.md` para elegir.
//! 4. [`cortar`]: de un plan (`plan.tsv`) saca cada clip en horizontal 1920×1080 con su `.srt`
//!    y en vertical 1080×1920 con subtítulos, con los mismos filtros que [`crate::vertical`].
//!
//! Las grabaciones solo se leen. Los temporales van a la carpeta temporal del sistema
//! (`%TEMP%\axolot-momentos`); a la de vídeos solo van los clips terminados. Las carpetas
//! salen de [`crate::carpetas`].

pub mod cortar;
pub mod puntuacion;
pub mod revision;
pub mod senales;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::marcas::Origen;
use crate::vertical::SinVentana;

/// `%TEMP%\axolot-momentos`.
pub fn trabajo_por_defecto() -> PathBuf {
    std::env::temp_dir().join("axolot-momentos")
}

/// `<Redes>\<AAAA-MM-DD de hoy>` (ver [`crate::carpetas::redes`]).
pub fn salida_por_defecto() -> PathBuf {
    crate::carpetas::redes().join(hoy())
}

#[cfg(not(windows))]
fn hoy() -> String {
    let (a, m, d, ..) = crate::linux::hora_local();
    format!("{a:04}-{m:02}-{d:02}")
}

#[cfg(windows)]
fn hoy() -> String {
    // SAFETY: llamada sin punteros.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
}

/// Cabecera de ffmpeg de un archivo (sale por stderr).
pub(crate) fn info(ff: &Path, p: &Path) -> String {
    Command::new(ff)
        .args(["-hide_banner", "-nostdin", "-i"])
        .arg(p)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .creation_flags_sin_ventana()
        .output()
        .map(|o| String::from_utf8_lossy(&o.stderr).into_owned())
        .unwrap_or_default()
}

/// ¿Es una partida completa? (no un clip, ni el resumen, ni una compresión a medias). Los
/// clips se reconocen con [`crate::clips::Reconocer`], no por un nombre fijo.
pub fn es_partida(p: &Path, clips: &crate::clips::Reconocer) -> bool {
    let Some(nombre) = p.file_name().map(|n| n.to_string_lossy().to_lowercase()) else {
        return false;
    };
    crate::clips::es_video(p)
        && !clips.es_clip(p)
        && !nombre.ends_with(" resumen.mp4")
        && !crate::comprimir::es_temporal(p)
}

/// Partidas de las rutas dadas (archivos o carpetas), ordenadas por nombre.
pub fn partidas(rutas: &[PathBuf]) -> Vec<PathBuf> {
    let clips = crate::clips::Reconocer::ahora();
    let mut v = Vec::new();
    for r in rutas {
        if r.is_dir() {
            if let Ok(d) = std::fs::read_dir(r) {
                v.extend(
                    d.flatten()
                        .map(|e| e.path())
                        .filter(|p| p.is_file() && es_partida(p, &clips)),
                );
            }
        } else if r.is_file() {
            v.push(r.clone());
        }
    }
    v.sort();
    v.dedup();
    v
}

/// Lee `<grabación> marcas.txt` (si existe) en segundos de la grabación.
pub fn marcas_de(video: &Path) -> Vec<(f64, Origen)> {
    std::fs::read_to_string(crate::marcas::ruta_marcas(video))
        .map(|t| {
            crate::marcas::leer(&t)
                .into_iter()
                .map(|(d, o)| (d.as_secs_f64(), o))
                .collect()
        })
        .unwrap_or_default()
}

/// Fecha y hora escritas en el nombre (`2026-11-24 18-45-01`, el formato de fábrica de OBS,
/// o con `_`, `T` o `.` entre las partes, en cualquier lugar del nombre), en segundos desde
/// una fecha fija (solo sirve para restar). `None` si el nombre no trae fecha.
pub fn hora_del_nombre(nombre: &str) -> Option<i64> {
    let b = nombre.as_bytes();
    (0..b.len()).find_map(|i| fecha_en(b.get(i..i + 19)?))
}

/// `AAAA-MM-DD hh-mm-ss` (con separadores flexibles) al principio de `b`.
fn fecha_en(b: &[u8]) -> Option<i64> {
    let digitos = |a: usize, z: usize| -> Option<i64> {
        let s = b.get(a..z)?;
        s.iter().all(u8::is_ascii_digit).then_some(())?;
        std::str::from_utf8(s).ok()?.parse().ok()
    };
    let sep = |i: usize, validos: &[u8]| b.get(i).is_some_and(|c| validos.contains(c));
    let fecha = sep(4, b"-_.") && sep(7, b"-_.");
    let medio = sep(10, b" _T-.");
    let hora = sep(13, b"-_.") && sep(16, b"-_.");
    if !(fecha && medio && hora) {
        return None;
    }
    let (y, mo, d) = (digitos(0, 4)?, digitos(5, 7)?, digitos(8, 10)?);
    let (h, mi, se) = (digitos(11, 13)?, digitos(14, 16)?, digitos(17, 19)?);
    let valida = (1970..=9999).contains(&y)
        && (1..=12).contains(&mo)
        && (1..=31).contains(&d)
        && h < 24
        && mi < 60
        && se < 61;
    if !valida {
        return None;
    }
    // Días desde 1970 (algoritmo de Howard Hinnant).
    let (y2, m2) = if mo <= 2 {
        (y - 1, mo + 9)
    } else {
        (y, mo - 3)
    };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * m2 + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let dias = era * 146_097 + doe - 719_468;
    Some(dias * 86_400 + h * 3600 + mi * 60 + se)
}

/// Segundos (desde 1970) de una hora del sistema de archivos.
fn segundos(t: std::io::Result<std::time::SystemTime>) -> Option<i64> {
    let d = t.ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    i64::try_from(d.as_secs()).ok()
}

/// Cuándo empezó la grabación y cuándo terminó de guardarse el clip, en la misma escala: por
/// la fecha de los nombres si los dos la traen, y si no por las horas de los archivos
/// (creación del video, última escritura del clip).
fn horas(video: &Path, clip: &Path) -> Option<(i64, i64)> {
    let nombre = |p: &Path| hora_del_nombre(&p.file_name()?.to_string_lossy());
    if let (Some(a), Some(b)) = (nombre(video), nombre(clip)) {
        return Some((a, b));
    }
    let v = std::fs::metadata(video).ok()?;
    let c = std::fs::metadata(clip).ok()?;
    Some((
        segundos(v.created()).or_else(|| segundos(v.modified()))?,
        segundos(c.modified())?,
    ))
}

/// Clips ya guardados (los de la lista de Axolot o con el prefijo de clips de OBS) que caen
/// dentro de esta grabación: `(nombre, inicio, fin)` en segundos de la grabación.
pub fn clips_existentes(ff: &Path, video: &Path, duracion: f64) -> Vec<(String, f64, f64)> {
    clips_entre(ff, video, duracion, &crate::clips::Reconocer::ahora())
}

fn clips_entre(
    ff: &Path,
    video: &Path,
    duracion: f64,
    clips: &crate::clips::Reconocer,
) -> Vec<(String, f64, f64)> {
    let Some(carpeta) = video.parent() else {
        return Vec::new();
    };
    let mut v = Vec::new();
    for e in std::fs::read_dir(carpeta).into_iter().flatten().flatten() {
        let p = e.path();
        let nombre = e.file_name().to_string_lossy().into_owned();
        if p == video || !crate::clips::es_video(&p) || !clips.es_clip(&p) {
            continue;
        }
        let Some((inicio, guardado)) = horas(video, &p) else {
            continue;
        };
        let fin = (guardado - inicio) as f64;
        if fin <= 0.0 || fin > duracion + 60.0 {
            continue;
        }
        let dur = crate::comprimir::duracion_de(&info(ff, &p)).unwrap_or(30.0);
        v.push((nombre, (fin - dur).max(0.0), fin));
    }
    v.sort_by(|a, b| a.1.total_cmp(&b.1));
    v
}

/// `h:mm:ss`.
pub fn hms(s: f64) -> String {
    let t = s.max(0.0).round() as u64;
    format!("{}:{:02}:{:02}", t / 3600, (t / 60) % 60, t % 60)
}

/// `h:mm:ss[.d]`, `mm:ss` o segundos → segundos.
pub fn leer_hms(t: &str) -> Option<f64> {
    let mut s = 0.0;
    for parte in t.trim().split(':') {
        s = s * 60.0 + parte.trim().parse::<f64>().ok()?;
    }
    Some(s)
}

/// Registro: a la consola (si la hay) y a `momentos.log` en la carpeta de trabajo.
pub struct Registro {
    archivo: Option<std::fs::File>,
    inicio: Instant,
}

impl Registro {
    pub fn nuevo(trabajo: &Path) -> Registro {
        let _ = std::fs::create_dir_all(trabajo);
        let archivo = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(trabajo.join("momentos.log"))
            .ok();
        Registro {
            archivo,
            inicio: Instant::now(),
        }
    }

    pub fn decir(&mut self, texto: &str) {
        let t = self.inicio.elapsed().as_secs();
        let linea = format!("[{:02}:{:02}] {texto}", t / 60, t % 60);
        println!("{linea}");
        let _ = std::io::stdout().flush();
        if let Some(f) = &mut self.archivo {
            let _ = writeln!(f, "{linea}");
        }
    }

    pub fn transcurrido(&self) -> Duration {
        self.inicio.elapsed()
    }
}

/// Opciones de la línea de órdenes.
#[derive(Debug, Clone, PartialEq)]
pub struct Opciones {
    pub accion: Accion,
    pub rutas: Vec<PathBuf>,
    pub trabajo: PathBuf,
    pub salida: PathBuf,
    pub candidatos: usize,
    pub clips: usize,
    pub forzar: bool,
    pub paralelo: usize,
    /// PID a esperar antes de empezar (el resumen de la partida, que lee el mismo archivo).
    pub tras: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accion {
    /// Solo señales (en caché) y candidatos.
    Senales,
    /// Señales, candidatos, transcripción y hojas de contacto → `candidatos.md`.
    Analizar,
    /// Transcribe los tramos de un plan (`clips\NN.srt`) para revisarlos antes de cortar.
    Subtitulos,
    /// Corta los clips de un plan.
    Cortar,
    /// Todo sin revisión: analiza, elige los mejores y los corta.
    Auto,
}

pub const AYUDA: &str = "\
axolot --momentos [opciones] <grabación o carpeta>...
    Busca los mejores momentos de las partidas completas (gritos, risas, golpes,
    marcas F9) y deja en la carpeta de trabajo candidatos.md con la transcripción
    y una hoja de contacto de cada candidato.
axolot --momentos --cortar <plan.tsv>      corta los clips del plan (horizontal + .srt,
                                           vertical con subtítulos y hoja de contacto)
axolot --momentos --subtitulos <plan.tsv>  solo transcribe los clips del plan (para
                                           corregir clips\\NN.srt antes de cortar)
axolot --momentos --auto <grabación>...    analiza, elige los mejores y los corta
axolot --momentos --senales <grabación>... solo mide las señales y puntúa

Opciones:
    --trabajo <carpeta>   temporales (por defecto %TEMP%\\axolot-momentos)
    --salida <carpeta>    clips terminados (por defecto «Redes» junto a las grabaciones de
                          OBS, en una carpeta con la fecha)
    --candidatos <n>      candidatos a revisar (70)
    --clips <n>           clips con --auto (20)
    --paralelo <n>        grabaciones a la vez al medir (2)
    --forzar              vuelve a medir aunque haya señales en caché
    --tras <pid>          espera a que termine ese proceso antes de empezar
";

pub fn leer_opciones(args: &[String]) -> Result<Opciones, String> {
    let mut o = Opciones {
        accion: Accion::Analizar,
        rutas: Vec::new(),
        trabajo: trabajo_por_defecto(),
        salida: salida_por_defecto(),
        candidatos: 70,
        clips: 20,
        forzar: false,
        paralelo: 2,
        tras: None,
    };
    let mut i = 0;
    let valor = |i: &mut usize| -> Result<String, String> {
        *i += 1;
        args.get(*i)
            .cloned()
            .ok_or_else(|| format!("missing value for {}", args[*i - 1]))
    };
    while i < args.len() {
        match args[i].as_str() {
            "--cortar" => o.accion = Accion::Cortar,
            "--subtitulos" => o.accion = Accion::Subtitulos,
            "--auto" => o.accion = Accion::Auto,
            "--senales" => o.accion = Accion::Senales,
            "--forzar" => o.forzar = true,
            "--tras" => o.tras = Some(valor(&mut i)?.parse().map_err(|_| "--tras <pid>")?),
            "--trabajo" => o.trabajo = valor(&mut i)?.into(),
            "--salida" => o.salida = valor(&mut i)?.into(),
            "--candidatos" => {
                o.candidatos = valor(&mut i)?.parse().map_err(|_| "--candidatos <n>")?
            }
            "--clips" => o.clips = valor(&mut i)?.parse().map_err(|_| "--clips <n>")?,
            "--paralelo" => {
                o.paralelo = valor(&mut i)?
                    .parse::<usize>()
                    .map_err(|_| "--paralelo <n>")?
                    .clamp(1, 2)
            }
            "-h" | "--help" | "--ayuda" => return Err(AYUDA.into()),
            x if x.starts_with("--") => return Err(format!("unknown option {x}\n\n{AYUDA}")),
            x => o.rutas.push(x.into()),
        }
        i += 1;
    }
    if o.rutas.is_empty() {
        return Err(AYUDA.into());
    }
    Ok(o)
}

/// Señales de cada partida (hasta `paralelo` ffmpeg a la vez), en el orden de `videos`.
pub fn medir_todas(
    ff: &Path,
    videos: &[PathBuf],
    o: &Opciones,
    reg: &mut Registro,
) -> Vec<(PathBuf, Result<senales::Senales, String>)> {
    use std::sync::mpsc::channel;
    use std::sync::{Arc, Mutex};
    let cola = Arc::new(Mutex::new(
        videos.iter().cloned().enumerate().collect::<Vec<_>>(),
    ));
    let (tx, rx) = channel::<(usize, String, Option<Result<senales::Senales, String>>)>();
    let mut hilos = Vec::new();
    for _ in 0..o.paralelo.min(videos.len()).max(1) {
        let (cola, tx, ff, trabajo, forzar) = (
            Arc::clone(&cola),
            tx.clone(),
            ff.to_path_buf(),
            o.trabajo.clone(),
            o.forzar,
        );
        hilos.push(std::thread::spawn(move || loop {
            let siguiente = cola.lock().ok().and_then(|mut c| {
                if c.is_empty() {
                    None
                } else {
                    Some(c.remove(0))
                }
            });
            let Some((n, v)) = siguiente else {
                break;
            };
            let nombre = nombre_de(&v);
            let carpeta = trabajo.join(&nombre);
            let t = Instant::now();
            let tx2 = tx.clone();
            let nombre2 = nombre.clone();
            let mut progreso = move |s: f64| {
                let _ = tx2.send((n, format!("{nombre2}: {} measured", hms(s)), None));
            };
            let r = senales::cargar_o_analizar(&ff, &v, &carpeta, forzar, &mut progreso);
            let msg = match &r {
                Ok((s, true)) => format!("{nombre}: cached signals ({})", hms(s.duracion)),
                Ok((s, false)) => format!(
                    "{nombre}: {} measured in {:.0} s",
                    hms(s.duracion),
                    t.elapsed().as_secs_f64()
                ),
                Err(e) => format!("{nombre}: could not analyze: {e}"),
            };
            let _ = tx.send((n, msg, Some(r.map(|(s, _)| s))));
        }));
    }
    drop(tx);
    let mut res: Vec<Option<Result<senales::Senales, String>>> = vec![None; videos.len()];
    for (n, msg, r) in rx {
        reg.decir(&msg);
        if let Some(r) = r {
            res[n] = Some(r);
        }
    }
    for h in hilos {
        let _ = h.join();
    }
    videos
        .iter()
        .cloned()
        .zip(res)
        .map(|(v, r)| (v, r.unwrap_or_else(|| Err("no result".into()))))
        .collect()
}

/// Nombre del archivo sin extensión.
pub fn nombre_de(p: &Path) -> String {
    p.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Argumentos para buscar los momentos de una partida recién grabada en un proceso aparte.
pub fn argumentos_aparte(
    video: &Path,
    tras: Option<u32>,
    salida: &Path,
) -> Vec<std::ffi::OsString> {
    let mut v: Vec<std::ffi::OsString> = vec!["--momentos".into(), "--auto".into()];
    if let Some(p) = tras {
        v.push("--tras".into());
        v.push(p.to_string().into());
    }
    v.push("--salida".into());
    v.push(salida.into());
    v.push(video.into());
    v
}

/// `axolot --momentos --auto` sobre `video` en un proceso aparte (sin ventana, prioridad baja)
/// que sigue aunque se cierre la app.
pub fn lanzar_aparte(
    video: &Path,
    tras: Option<u32>,
    salida: &Path,
) -> Result<std::process::Child, String> {
    crate::proceso::aparte(&argumentos_aparte(video, tras, salida))
}

/// Clips que dejó `--auto` de esta partida en `salida` (sin contar las versiones verticales).
pub fn clips_hechos(salida: &Path, video: &Path) -> usize {
    let partida = nombre_de(video);
    std::fs::read_dir(salida).map_or(0, |d| {
        d.flatten()
            .filter(|e| {
                let n = e.file_name().to_string_lossy().into_owned();
                n.contains(&partida) && n.ends_with(".mp4") && !n.ends_with(" vertical.mp4")
            })
            .count()
    })
}

/// Punto de entrada de `axolot --momentos …` (lo que va detrás de `--momentos`).
pub fn ejecutar(args: &[String]) -> Result<(), String> {
    let o = leer_opciones(args)?;
    let ff = crate::vertical::ffmpeg().ok_or(crate::vertical::NO_HAY_FFMPEG)?;
    let mut reg = Registro::nuevo(&o.trabajo);
    reg.decir(&format!("axolot --momentos {}", args.join(" ")));
    if let Some(pid) = o.tras {
        reg.decir("waiting for the session summary to finish…");
        crate::comprimir::esperar_proceso(pid, crate::comprimir::ESPERA_RESUMEN);
    }
    match o.accion {
        Accion::Cortar | Accion::Subtitulos => {
            let plan_ruta = &o.rutas[0];
            let texto = std::fs::read_to_string(plan_ruta)
                .map_err(|e| format!("{}: {e}", plan_ruta.display()))?;
            let plan = cortar::leer_plan(&texto, &crate::carpetas::grabaciones())?;
            cortar::ejecutar(&ff, &plan, &o, o.accion == Accion::Subtitulos, &mut reg)
        }
        Accion::Senales | Accion::Analizar | Accion::Auto => {
            let videos = partidas(&o.rutas);
            if videos.is_empty() {
                return Err("no recordings in those paths".into());
            }
            reg.decir(&format!("{} recordings", videos.len()));
            let medidas = medir_todas(&ff, &videos, &o, &mut reg);
            let mut partidas_ok = Vec::new();
            let mut fallidas = Vec::new();
            for (v, r) in medidas {
                match r {
                    Ok(s) => {
                        let marcas = marcas_de(&v);
                        let clips = clips_existentes(&ff, &v, s.duracion);
                        partidas_ok.push(puntuacion::Partida {
                            video: v,
                            senales: s,
                            marcas,
                            clips,
                        });
                    }
                    Err(e) => fallidas.push((v, e)),
                }
            }
            std::fs::write(
                o.trabajo.join("inventario.md"),
                puntuacion::inventario(&partidas_ok, &fallidas),
            )
            .map_err(|e| e.to_string())?;
            let mut cands = puntuacion::candidatos(&partidas_ok, o.candidatos);
            reg.decir(&format!(
                "{} candidates from {} recordings",
                cands.len(),
                partidas_ok.len()
            ));
            if o.accion != Accion::Senales {
                revision::revisar(&ff, &partidas_ok, &mut cands, &o, &mut reg)?;
            }
            revision::escribir_informe(&partidas_ok, &cands, &fallidas, &o)?;
            reg.decir(&format!(
                "report: {}",
                o.trabajo.join("candidatos.md").display()
            ));
            if o.accion == Accion::Auto {
                let plan = cortar::plan_automatico(&partidas_ok, &cands, o.clips);
                std::fs::write(o.trabajo.join("plan.tsv"), cortar::escribir_plan(&plan))
                    .map_err(|e| e.to_string())?;
                cortar::ejecutar(&ff, &plan, &o, false, &mut reg)?;
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconoce_las_partidas() {
        let g = std::env::temp_dir().join("Grabaciones");
        let c = crate::clips::Reconocer::con("Replay", "");
        assert!(es_partida(&g.join("2026-11-24 18-45-01.mkv"), &c));
        assert!(es_partida(&g.join("2026-11-24 18-45-01.mp4"), &c));
        assert!(!es_partida(
            &g.join("Replay 2026-11-24 18-45-45 (reacción).mp4"),
            &c
        ));
        assert!(!es_partida(&g.join("2026-11-23 19-40-21 resumen.mp4"), &c));
        assert!(!es_partida(
            &g.join("2026-11-25 11-28-12.comprimiendo.mp4"),
            &c
        ));
        assert!(!es_partida(&g.join("2026-11-23 19-40-21 marcas.txt"), &c));
    }

    #[test]
    fn clips_de_la_partida_con_cualquier_nombre() {
        let dir =
            std::env::temp_dir().join(format!("axolot-momentos-clips-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let video = dir.join("2026-11-24 18-45-01.mkv");
        std::fs::write(&video, b"x").unwrap();
        // Con fecha en el nombre (prefijo de fábrica) y uno movido por Axolot con otro nombre.
        std::fs::write(dir.join("Replay 2026-11-24 18-50-01.mkv"), b"x").unwrap();
        let movido = dir.join("Astro Bot 2026-11-24 18-55-01.mp4");
        std::fs::write(&movido, b"x").unwrap();
        std::fs::write(dir.join("Replay 2026-11-25 10-00-00.mkv"), b"x").unwrap();
        let c = crate::clips::Reconocer::con("Replay", &format!("{}\n", movido.display()));
        // Sin ffmpeg (ruta que no existe) la duración de cada clip es 30 s.
        let ff = dir.join("no-hay-ffmpeg");
        let v = clips_entre(&ff, &video, 3600.0, &c);
        let fines: Vec<f64> = v.iter().map(|x| x.2).collect();
        assert_eq!(fines, [300.0, 600.0], "{v:?}");
        // Nombres sin fecha: por la hora de los archivos (recién escritos: dentro de la partida).
        let sin = dir.join("partida.mkv");
        std::fs::write(&sin, b"x").unwrap();
        let replay = dir.join("Replay.mkv");
        std::fs::write(&replay, b"x").unwrap();
        let ahora = std::time::SystemTime::now();
        std::fs::File::options()
            .write(true)
            .open(&replay)
            .unwrap()
            .set_modified(ahora + Duration::from_secs(120))
            .unwrap();
        let v = clips_entre(&ff, &sin, 3600.0, &c);
        assert_eq!(v.len(), 1, "{v:?}");
        assert_eq!(v[0].0, "Replay.mkv");
        assert!((110.0..=130.0).contains(&v[0].2), "{v:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn horas_y_nombres() {
        // Formato de fábrica de OBS (con espacio) y otros habituales.
        let a = hora_del_nombre("2026-11-24 18-45-01.mkv").unwrap();
        let b = hora_del_nombre("Replay 2026-11-24 19-31-11 (reacción).mp4").unwrap();
        assert_eq!(b - a, 46 * 60 + 10);
        assert_eq!(hora_del_nombre("partida_2026-11-24_18-45-01.mp4"), Some(a));
        assert_eq!(hora_del_nombre("Juego 2026.11.24T18.45.01.mov"), Some(a));
        // Un número que empieza con 20 antes de la fecha no la tapa.
        assert_eq!(
            hora_del_nombre("1920x1080 2026-11-24 18-45-01.mp4"),
            Some(a)
        );
        assert_eq!(
            hora_del_nombre("Vídeo ñ 🎮 2026-11-24 18-45-01.mp4"),
            Some(a)
        );
        // Cruza la medianoche y el cambio de mes.
        let c = hora_del_nombre("2026-11-30 23-59-59.mp4").unwrap();
        let d = hora_del_nombre("Replay 2026-12-01 00-00-09.mp4").unwrap();
        assert_eq!(d - c, 10);
        assert_eq!(hora_del_nombre("sin fecha.mp4"), None);
        assert_eq!(hora_del_nombre("2026-13-40 99-99-99.mp4"), None);
        assert_eq!(hora_del_nombre(""), None);
        assert_eq!(hms(3723.4), "1:02:03");
        assert_eq!(leer_hms("1:02:03.5"), Some(3723.5));
        assert_eq!(leer_hms("02:03"), Some(123.0));
        assert_eq!(leer_hms("x"), None);
    }

    #[test]
    fn opciones() {
        let a = |v: &[&str]| leer_opciones(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        let o = a(&["--candidatos", "60", "--paralelo", "5", "partida 1.mp4"]).unwrap();
        assert_eq!(o.accion, Accion::Analizar);
        assert_eq!((o.candidatos, o.paralelo), (60, 2));
        assert_eq!(o.rutas, vec![PathBuf::from("partida 1.mp4")]);
        assert!(o.trabajo.ends_with("axolot-momentos"));
        assert_eq!(a(&["--cortar", "plan.tsv"]).unwrap().accion, Accion::Cortar);
        assert!(a(&[]).is_err() && a(&["--nada", "x"]).is_err());
        assert!(a(&["--clips"]).is_err());
    }

    #[test]
    fn proceso_aparte_tras_el_resumen() {
        let dir = std::env::temp_dir();
        let partida = dir.join("Mis vídeos").join("2026-11-26 21-00-00.mkv");
        let redes = dir.join("Redes").join("2026-11-26");
        let v = argumentos_aparte(&partida, Some(42), &redes);
        let s: Vec<String> = v.iter().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(s[0], "--momentos");
        let o = leer_opciones(&s[1..]).unwrap();
        assert_eq!(o.accion, Accion::Auto);
        assert_eq!(o.tras, Some(42));
        assert_eq!(o.salida, redes);
        assert_eq!(o.rutas, vec![partida]);
        let sin = argumentos_aparte(Path::new("x.mp4"), None, Path::new("r"));
        assert_eq!(
            leer_opciones(
                &sin[1..]
                    .iter()
                    .map(|a| a.to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
            )
            .unwrap()
            .tras,
            None
        );
        assert!(a_tras_invalido().is_err());
    }

    fn a_tras_invalido() -> Result<Opciones, String> {
        leer_opciones(&["--tras".to_owned(), "x".to_owned(), "v.mp4".to_owned()])
    }
}
