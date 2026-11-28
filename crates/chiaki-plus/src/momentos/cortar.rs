// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Corte de los clips elegidos (`plan.tsv`), recodificando desde la grabación completa
//! (decodificada por la GPU) en una sola pasada que saca las dos versiones:
//!
//! - Horizontal 1920×1080 60 fps H.264 (X y YouTube), sin subtítulos quemados y con su `.srt`.
//! - Vertical 1080×1920 60 fps H.264 (TikTok, Reels y Shorts) con el encuadre «Recorte» + CAS
//!   de [`crate::vertical`] y los subtítulos quemados con [`crate::subtitulos::ESTILO`].
//!
//! Audio de las dos: la mezcla con el juego bajando bajo tu voz y la de Discord (ducking) y
//! volumen a −14 LUFS, con los mismos filtros que [`crate::vertical`]. Se codifica en la
//! carpeta de trabajo (la temporal del sistema) y a la carpeta de salida solo se copian los
//! archivos terminados.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::puntuacion::{Candidato, Partida};
use super::revision::{self, Linea};
use super::{hms, leer_hms, Opciones, Registro};
use crate::vertical::{self, Destino, Encuadre, SinVentana};

/// Un clip del plan.
#[derive(Debug, Clone, PartialEq)]
pub struct Corte {
    pub n: usize,
    pub video: PathBuf,
    pub inicio: f64,
    pub fin: f64,
    pub titulo: String,
}

impl Corte {
    pub fn duracion(&self) -> f64 {
        self.fin - self.inicio
    }

    /// `01 - <título>`.
    pub fn base(&self) -> String {
        format!("{:02} - {}", self.n, nombre_seguro(&self.titulo))
    }
}

/// Quita lo que Windows no admite en un nombre de archivo.
pub fn nombre_seguro(t: &str) -> String {
    let s: String = t
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let s = s.trim_end_matches(['.', ' ']).to_owned();
    if s.is_empty() {
        "clip".into()
    } else {
        s.chars().take(80).collect()
    }
}

/// Lee el plan: `n<TAB>grabación<TAB>inicio<TAB>fin<TAB>título` (tiempos `h:mm:ss[.d]`).
/// Una grabación sin carpeta se busca en `carpeta`.
pub fn leer_plan(texto: &str, carpeta: &Path) -> Result<Vec<Corte>, String> {
    let mut v = Vec::new();
    for (i, l) in texto.lines().enumerate() {
        let l = l.trim_end();
        if l.trim().is_empty() || l.trim_start().starts_with('#') {
            continue;
        }
        let c: Vec<&str> = l.split('\t').map(str::trim).collect();
        let error = |q: &str| format!("plan, line {}: {q}", i + 1);
        if c.len() < 5 {
            return Err(error("5 tab-separated columns are required"));
        }
        let n = c[0].parse().map_err(|_| error("number"))?;
        let video = PathBuf::from(c[1]);
        let video = if video.parent().is_some_and(|p| !p.as_os_str().is_empty()) {
            video
        } else {
            carpeta.join(video)
        };
        let inicio = leer_hms(c[2]).ok_or_else(|| error("start"))?;
        let fin = leer_hms(c[3]).ok_or_else(|| error("end"))?;
        if fin <= inicio {
            return Err(error("the end is before the start"));
        }
        v.push(Corte {
            n,
            video,
            inicio,
            fin,
            titulo: c[4].to_owned(),
        });
    }
    Ok(v)
}

pub fn escribir_plan(plan: &[Corte]) -> String {
    let mut t = String::from("# n\tgrabación\tinicio\tfin\ttítulo\n");
    for c in plan {
        t.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\n",
            c.n,
            c.video.display(),
            tiempo_plan(c.inicio),
            tiempo_plan(c.fin),
            c.titulo
        ));
    }
    t
}

fn tiempo_plan(s: f64) -> String {
    let d = (s * 10.0).round() / 10.0;
    let ent = d.trunc();
    let dec = ((d - ent) * 10.0).round() as u32;
    if dec == 0 {
        hms(ent)
    } else {
        format!("{}.{dec}", hms(ent))
    }
}

/// Plan sin revisión: los mejores candidatos sin solaparse, máximo 3 por partida, de 5–8 s
/// antes del pico a 3 s después de la última reacción (15–45 s).
pub fn plan_automatico(partidas: &[Partida], cands: &[Candidato], clips: usize) -> Vec<Corte> {
    let mut plan: Vec<Corte> = Vec::new();
    let mut por_partida = vec![0usize; partidas.len()];
    for c in cands {
        if plan.len() >= clips || por_partida[c.partida] >= 3 {
            continue;
        }
        let p = &partidas[c.partida];
        let ev = super::puntuacion::eventos(&p.senales);
        let mut ultimo = c.pico as usize;
        for (i, e) in ev.iter().enumerate().skip(c.pico as usize).take(30) {
            if e.micro > 0.0 || e.voces > 0.0 {
                ultimo = i;
            }
        }
        let inicio = (c.pico - 7.0).max(0.0);
        let fin = (ultimo as f64 + 3.0)
            .max(inicio + 15.0)
            .min(inicio + 45.0)
            .min(p.senales.duracion);
        if plan
            .iter()
            .any(|x| x.video == p.video && x.inicio < fin && inicio < x.fin)
        {
            continue;
        }
        por_partida[c.partida] += 1;
        plan.push(Corte {
            n: plan.len() + 1,
            video: p.video.clone(),
            inicio,
            fin,
            titulo: format!("{} {}", p.nombre(), hms(c.pico).replace(':', "-")),
        });
    }
    plan
}

/// Grafo de audio: juego con ducking bajo tu voz y la de Discord, más las dos voces, a
/// −14 LUFS; salidas `[ah]` y `[av]`.
pub fn grafo_audio(pistas: usize) -> Option<String> {
    let fin = format!(",{},asplit=2[ah][av]", vertical::VOLUMEN);
    match pistas {
        0 => None,
        4.. => Some(format!(
            "[0:a:2]asplit=2[mv][mk];[0:a:3]asplit=2[dv][dk];\
             [mk][dk]amix=inputs=2:normalize=0:duration=longest[sc];\
             [0:a:1][sc]{}[jd];\
             [jd][mv][dv]amix=inputs=3:normalize=0:duration=longest{fin}",
            vertical::DUCKING
        )),
        _ => vertical::grafo_audio(vertical::Audio::JuegoMicro, pistas, 0, "am", false)
            .map(|g| format!("{g};[am]anull{fin}")),
    }
}

/// Argumentos de ffmpeg para las dos versiones. `srt` es un nombre simple: ffmpeg corre en
/// su carpeta (así no hay que escapar rutas de Windows dentro del filtro).
#[allow(clippy::too_many_arguments)]
pub fn argumentos(
    entrada: &[&str],
    c: &Corte,
    pistas: usize,
    srt: Option<&str>,
    horizontal: &Path,
    vertical_mp4: &Path,
    hardware: bool,
) -> Vec<std::ffi::OsString> {
    let gpu = crate::codificador::gpu(); // Extra
    let mut v: Vec<std::ffi::OsString> = ["-hide_banner", "-nostdin", "-loglevel", "error", "-y"]
        .map(Into::into)
        .into();
    v.extend(entrada.iter().map(Into::into));
    v.extend([
        "-ss".into(),
        format!("{:.3}", c.inicio).into(),
        "-t".into(),
        format!("{:.3}", c.duracion()).into(),
        "-i".into(),
        c.video.clone().into(),
    ]);
    let recorte = vertical::filtro_video(Encuadre::Recorte).replacen("[0:v]", "[v0]", 1);
    let recorte = match recorte.strip_suffix("[v]") {
        Some(r) => r.to_owned(),
        None => recorte,
    };
    let mut g = format!("[0:v]fps=60,split=2[h0][v0];[h0]setsar=1,format=yuv420p[h];{recorte}");
    match srt {
        Some(s) => g.push_str(&format!(
            "[vs];[vs]subtitles=f={s}:force_style='{}'[v]",
            crate::subtitulos::ESTILO
        )),
        None => g.push_str("[v]"),
    }
    let audio = grafo_audio(pistas);
    if let Some(a) = &audio {
        g.push(';');
        g.push_str(a);
    }
    v.extend(["-filter_complex".into(), g.into()]);
    // Extra: el codificador de la GPU en uso (NVENC con NVIDIA, AMF con AMD).
    let gpu_args = crate::codificador::h264(gpu, "20M", "30M", Some("40M"));
    let video_h: &[&str] = if hardware {
        &gpu_args
    } else {
        &[
            "-c:v", "libx264", "-preset", "medium", "-crf", "18", "-maxrate", "30M", "-bufsize",
            "40M",
        ]
    };
    let video_v = Destino::Vertical(Encuadre::Recorte).video_con(hardware, gpu);
    for (mapa, aud, cod, salida) in [
        ("[h]", "[ah]", video_h, horizontal),
        ("[v]", "[av]", &video_v, vertical_mp4),
    ] {
        v.extend(["-map".into(), mapa.into()]);
        if audio.is_some() {
            v.extend(["-map".into(), aud.into()]);
        }
        v.extend(cod.iter().map(Into::into));
        v.extend(vertical::SALIDA_COMUN.iter().map(Into::into));
        v.push(salida.into());
    }
    v
}

/// Subtítulos del clip (`clips\NN.srt` en la carpeta de trabajo; tiempos desde el inicio
/// del clip). Si ya existe se respeta (por si se corrigió a mano).
pub fn subtitulos_de(
    ff: &Path,
    c: &Corte,
    pistas: usize,
    dir: &Path,
    reg: &mut Registro,
) -> Result<PathBuf, String> {
    let srt = dir.join(format!("{:02}.srt", c.n));
    if srt.is_file() {
        return Ok(srt);
    }
    let Some(w) = crate::subtitulos::disponible() else {
        std::fs::write(&srt, "").map_err(|e| e.to_string())?;
        reg.decir("whisper is not installed: clip without subtitles");
        return Ok(srt);
    };
    let mut todas: Vec<Linea> = Vec::new();
    for (nombre, pista) in [("micro", 2usize), ("voces", 3)] {
        if pistas <= pista {
            continue;
        }
        let base = dir.join(format!("{:02} {nombre}", c.n));
        // Pista del juego, para descartar lo que el micrófono oye de los parlantes.
        let juego = (pistas > 2).then_some(1);
        match revision::transcribir_por_trozos(
            ff,
            &w,
            &c.video,
            pista,
            juego,
            c.inicio,
            c.duracion(),
            &base,
        ) {
            Ok(Some(l)) => todas = revision::juntar(todas, l),
            Ok(None) => {}
            Err(e) => reg.decir(&format!("  {nombre}: {e}")),
        }
    }
    std::fs::write(&srt, revision::escribir_srt(&todas)).map_err(|e| e.to_string())?;
    Ok(srt)
}

/// Corta todos los clips del plan. Con `solo_subtitulos`, solo deja los `.srt` para revisarlos.
pub fn ejecutar(
    ff: &Path,
    plan: &[Corte],
    o: &Opciones,
    solo_subtitulos: bool,
    reg: &mut Registro,
) -> Result<(), String> {
    let dir = o.trabajo.join("clips");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    if !solo_subtitulos {
        std::fs::create_dir_all(&o.salida).map_err(|e| format!("{}: {e}", o.salida.display()))?;
    }
    let mut errores = Vec::new();
    for c in plan {
        let info = super::info(ff, &c.video);
        let pistas = info
            .lines()
            .filter(|l| l.trim_start().starts_with("Stream #") && l.contains(": Audio:"))
            .count();
        let srt = subtitulos_de(ff, c, pistas, &dir, reg)?;
        let lineas = revision::leer_srt(&std::fs::read_to_string(&srt).unwrap_or_default());
        if solo_subtitulos {
            reg.decir(&format!(
                "{}: {} lines in {}",
                c.base(),
                lineas.len(),
                srt.display()
            ));
            continue;
        }
        match cortar_uno(
            ff,
            c,
            &info,
            pistas,
            &srt,
            !lineas.is_empty(),
            &dir,
            &o.salida,
        ) {
            Ok(()) => reg.decir(&format!(
                "{} ({:.0} s) ready in {}",
                c.base(),
                c.duracion(),
                o.salida.display()
            )),
            Err(e) => {
                reg.decir(&format!("{}: {e}", c.base()));
                errores.push(format!("{}: {e}", c.base()));
            }
        }
    }
    if errores.is_empty() {
        Ok(())
    } else {
        Err(errores.join("\n"))
    }
}

#[allow(clippy::too_many_arguments)]
fn cortar_uno(
    ff: &Path,
    c: &Corte,
    info: &str,
    pistas: usize,
    srt: &Path,
    con_subtitulos: bool,
    dir: &Path,
    salida: &Path,
) -> Result<(), String> {
    let h = dir.join(format!("{:02} horizontal.mp4", c.n));
    let v = dir.join(format!("{:02} vertical.mp4", c.n));
    let nombre_srt = srt
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let entrada = revision::entrada_gpu(info);
    let mut error = String::new();
    let mut hecho = false;
    // Si la GPU falla, todo por el procesador: también la lectura (el decodificador nativo
    // de AV1 no tiene versión por procesador).
    for hardware in [true, false] {
        let o = Command::new(ff)
            .args(argumentos(
                if hardware { &entrada[..] } else { &[] },
                c,
                pistas,
                con_subtitulos.then_some(nombre_srt.as_str()),
                &h,
                &v,
                hardware,
            ))
            .current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .creation_flags_sin_ventana()
            .output()
            .map_err(|e| format!("ffmpeg: {e}"))?;
        if o.status.success() && h.is_file() && v.is_file() {
            hecho = true;
            break;
        }
        error = String::from_utf8_lossy(&o.stderr)
            .lines()
            .rfind(|l| !l.trim().is_empty())
            .unwrap_or("ffmpeg failed")
            .to_owned();
    }
    if !hecho {
        return Err(error);
    }
    // Hoja de contacto del clip: 12 fotogramas repartidos, tiempos desde el inicio del clip.
    let hoja = dir.join(format!("{:02} hoja.jpg", c.n));
    let paso = c.duracion() / 12.0;
    revision::hoja(ff, &[], &h, 0.0, paso, 12, 0.0, 480, &hoja)?;
    let base = c.base();
    for (de, a) in [
        (&h, format!("{base}.mp4")),
        (&v, format!("{base} vertical.mp4")),
        (&hoja, format!("{base} hoja.jpg")),
    ] {
        copiar(de, &salida.join(a))?;
    }
    if con_subtitulos {
        copiar(srt, &salida.join(format!("{base}.srt")))?;
    }
    for t in [&h, &v] {
        let _ = std::fs::remove_file(t);
    }
    Ok(())
}

/// Copia y comprueba el tamaño.
fn copiar(de: &Path, a: &Path) -> Result<(), String> {
    let n = std::fs::copy(de, a).map_err(|e| format!("{}: {e}", a.display()))?;
    let esperado = std::fs::metadata(de).map(|m| m.len()).unwrap_or(0);
    if n != esperado {
        return Err(format!("incomplete copy of {}", a.display()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nombres_de_archivo() {
        assert_eq!(
            nombre_seguro("¿Qué fue eso?: la poli"),
            "¿Qué fue eso la poli"
        );
        assert_eq!(nombre_seguro("  ...  "), "clip");
        assert_eq!(nombre_seguro("fin."), "fin");
        let c = Corte {
            n: 1,
            video: PathBuf::from("g.mp4"),
            inicio: 10.0,
            fin: 40.5,
            titulo: "Choque/épico".into(),
        };
        assert_eq!(c.base(), "01 - Choque épico");
        assert_eq!(c.duracion(), 30.5);
    }

    #[test]
    fn plan_ida_y_vuelta() {
        let g = std::env::temp_dir().join("Grabaciones");
        let otra_carpeta = std::env::temp_dir()
            .join("Otra carpeta")
            .join("partida y.mkv");
        let t = format!(
            "# comentario\n1\tpartida x.mp4\t1:54:10\t1:54:40.5\tLa poli\n\n2\t{}\t05:00\t05:30\tOtro\n",
            otra_carpeta.display()
        );
        let p = leer_plan(&t, &g).unwrap();
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].video, g.join("partida x.mp4"));
        assert_eq!((p[0].inicio, p[0].fin), (6850.0, 6880.5));
        assert_eq!(p[1].video, otra_carpeta);
        let otra = leer_plan(&escribir_plan(&p), &g).unwrap();
        assert_eq!(otra, p);
        assert!(leer_plan("1\tx\t10\t5\tmal", Path::new("")).is_err());
        assert!(leer_plan("1\tx\t10", Path::new("")).is_err());
    }

    #[test]
    fn arma_las_dos_versiones() {
        let c = Corte {
            n: 3,
            video: PathBuf::from("partida x.mp4"),
            inicio: 100.0,
            fin: 130.0,
            titulo: "t".into(),
        };
        let a: Vec<String> = argumentos(
            &["-hwaccel", "d3d11va", "-c:v", "av1"],
            &c,
            5,
            Some("03.srt"),
            Path::new("h.mp4"),
            Path::new("v.mp4"),
            true,
        )
        .iter()
        .map(|x| x.to_string_lossy().into_owned())
        .collect();
        let j = a.join(" ");
        assert!(j.contains("-hwaccel d3d11va -c:v av1 -ss 100.000 -t 30.000 -i partida x.mp4"));
        assert!(j.contains("[0:v]fps=60,split=2[h0][v0];[h0]setsar=1,format=yuv420p[h];[v0]crop="));
        assert!(j.contains(
            "format=yuv420p[vs];[vs]subtitles=f=03.srt:force_style='FontName=Arial Black"
        ));
        assert!(j.contains("[0:a:1][sc]sidechaincompress") && j.contains("amix=inputs=3"));
        assert!(j.contains("loudnorm=I=-14:TP=-1.5:LRA=11,asplit=2[ah][av]"));
        assert!(j.contains("-map [h] -map [ah] -c:v h264_amf") && j.contains("-b:v 20M"));
        assert!(j.contains("-map [v] -map [av] -c:v h264_amf") && j.contains("-b:v 16M"));
        assert!(j.ends_with("+faststart v.mp4"));
        let sin = argumentos(&[], &c, 3, None, Path::new("h"), Path::new("v"), false)
            .iter()
            .map(|x| x.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            sin.contains("cas=strength=0.45,setsar=1,format=yuv420p[v];[0:a:2]asplit"),
            "{sin}"
        );
        assert!(sin.contains("[am]anull,loudnorm") && sin.contains("libx264"));
        assert_eq!(grafo_audio(0), None);
    }
}
