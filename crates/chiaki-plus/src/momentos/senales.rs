// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Señales baratas de una grabación, segundo a segundo, en una sola lectura del archivo:
//!
//! - Volumen del juego, del micrófono y de las voces de Discord: ffmpeg decodifica las pistas
//!   y las manda por tubería (mono, 8 kHz, f32) a este proceso, que mide bloques de 100 ms.
//!   No se escribe audio en disco.
//! - Imagen: solo los fotogramas clave (`-skip_frame nokey`, decodificados por la GPU, ver
//!   `revision::HWACCEL`), reducidos a 64×36: cortes de escena (`scdet`), cuánto cambia la imagen
//!   (`mafd`, casi 0 = menú, pausa o carga), brillo medio y tramos en negro (`blackdetect`).
//!
//! El resultado se guarda en un `.tsv` pequeño en la carpeta de trabajo para no repetirlo.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use crate::vertical::SinVentana;

/// Frecuencia del audio que llega por la tubería.
pub const HZ: usize = 8000;
/// Muestras de un bloque de 100 ms.
const BLOQUE: usize = HZ / 10;
/// Silencio digital.
pub const SILENCIO_DB: f32 = -90.0;
const VERSION: &str = "# momentos señales v3";

/// Volumen de un segundo de una pista, en dBFS.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Nivel {
    /// Energía media del segundo.
    pub rms: f32,
    /// El bloque de 100 ms más fuerte del segundo.
    pub pico: f32,
}

impl Default for Nivel {
    fn default() -> Self {
        Nivel {
            rms: SILENCIO_DB,
            pico: SILENCIO_DB,
        }
    }
}

/// Un fotograma clave.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clave {
    /// Segundo de la grabación.
    pub t: f32,
    /// Diferencia media con el fotograma clave anterior (0–100; < 0,5 = imagen quieta).
    pub mafd: f32,
    /// Puntuación de corte de escena de `scdet` (0–100).
    pub corte: f32,
    /// Brillo medio (0–255).
    pub luz: f32,
    /// Cuánto cambia la franja izquierda (¼ del ancho) desde el fotograma clave anterior.
    /// En el menú de pausa de GTA VI el fondo se mueve difuminado, pero el panel de la
    /// izquierda queda quieto (< 1); jugando pasa de 15. `NaN` si no se midió.
    pub izq: f32,
}

impl Default for Clave {
    fn default() -> Self {
        Clave {
            t: 0.0,
            mafd: 0.0,
            corte: 0.0,
            luz: 0.0,
            izq: f32::NAN,
        }
    }
}

/// Todas las señales de una grabación.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Senales {
    pub duracion: f64,
    /// Pistas de audio del archivo.
    pub pistas: usize,
    pub juego: Vec<Nivel>,
    pub micro: Vec<Nivel>,
    pub voces: Vec<Nivel>,
    /// Por segundo: cuánto se parece el micrófono al juego (0–1; ver [`ECO`]). Vacío si
    /// no hay pistas separadas.
    pub eco: Vec<f32>,
    pub claves: Vec<Clave>,
    /// Tramos en negro `(inicio, fin)` en segundos.
    pub negro: Vec<(f32, f32)>,
}

/// Desde este parecido, lo que suena en el micrófono es el juego oído por los parlantes
/// (medido en partidas de GTA VI: el juego da 0,7–0,95; una voz de la casa, ~0,1).
pub const ECO: f32 = 0.6;

impl Senales {
    /// Segundos con datos de audio.
    pub fn segundos(&self) -> usize {
        self.juego.len()
    }

    /// ¿Lo que se oye en el micrófono en ese segundo es el juego?
    pub fn es_eco(&self, s: usize) -> bool {
        self.eco.get(s).is_some_and(|&e| e >= ECO)
    }

    /// Lee el formato de [`Senales::escribir`].
    pub fn leer(texto: &str) -> Option<Senales> {
        let mut l = texto.lines();
        if l.next()? != VERSION {
            return None;
        }
        let mut s = Senales::default();
        for linea in l {
            let c: Vec<&str> = linea.split('\t').collect();
            let f = |i: usize| c.get(i).and_then(|x| x.parse::<f32>().ok());
            match c.first().copied() {
                Some("duracion") => s.duracion = c.get(1)?.parse().ok()?,
                Some("pistas") => s.pistas = c.get(1)?.parse().ok()?,
                Some("a") => {
                    let n = |i, j| Nivel {
                        rms: f(i).unwrap_or(SILENCIO_DB),
                        pico: f(j).unwrap_or(SILENCIO_DB),
                    };
                    s.juego.push(n(2, 3));
                    s.micro.push(n(4, 5));
                    s.voces.push(n(6, 7));
                    if let Some(e) = f(8) {
                        s.eco.push(e);
                    }
                }
                Some("v") => s.claves.push(Clave {
                    t: f(1)?,
                    mafd: f(2)?,
                    corte: f(3)?,
                    luz: f(4)?,
                    izq: f(5).unwrap_or(f32::NAN),
                }),
                Some("n") => s.negro.push((f(1)?, f(2)?)),
                _ => {}
            }
        }
        Some(s)
    }

    pub fn escribir(&self) -> String {
        let mut t = format!(
            "{VERSION}\nduracion\t{:.2}\npistas\t{}\n",
            self.duracion, self.pistas
        );
        let nada = Nivel::default();
        for i in 0..self.segundos() {
            let (j, m, v) = (
                self.juego[i],
                self.micro.get(i).copied().unwrap_or(nada),
                self.voces.get(i).copied().unwrap_or(nada),
            );
            t.push_str(&format!(
                "a\t{i}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t{:.1}",
                j.rms, j.pico, m.rms, m.pico, v.rms, v.pico
            ));
            if !self.eco.is_empty() {
                t.push_str(&format!("\t{:.2}", self.eco.get(i).copied().unwrap_or(0.0)));
            }
            t.push('\n');
        }
        for c in &self.claves {
            t.push_str(&format!(
                "v\t{:.2}\t{:.3}\t{:.3}\t{:.2}\t{:.3}\n",
                c.t, c.mafd, c.corte, c.luz, c.izq
            ));
        }
        for (a, b) in &self.negro {
            t.push_str(&format!("n\t{a:.2}\t{b:.2}\n"));
        }
        t
    }

    /// ¿Imagen en negro o quieta (menú, pausa, carga) en ese segundo?
    pub fn imagen_muerta(&self, s: usize) -> bool {
        let t = s as f32;
        if self.negro.iter().any(|&(a, b)| t >= a && t < b) {
            return true;
        }
        // El fotograma clave más cercano (cada ~2 s).
        let i = self.claves.partition_point(|c| c.t <= t);
        let cerca = [i.checked_sub(1), Some(i)]
            .into_iter()
            .flatten()
            .filter_map(|k| self.claves.get(k))
            .min_by(|a, b| (a.t - t).abs().total_cmp(&(b.t - t).abs()));
        cerca.is_some_and(|c| {
            (c.t - t).abs() <= 3.0 && (c.mafd < 0.4 || c.luz < 22.0 || c.izq < 1.0)
        })
    }

    /// Mayor corte de escena entre `[a, b)` segundos.
    pub fn corte_max(&self, a: f32, b: f32) -> f32 {
        let i = self.claves.partition_point(|c| c.t < a);
        self.claves[i..]
            .iter()
            .take_while(|c| c.t < b)
            .map(|c| c.corte)
            .fold(0.0, f32::max)
    }
}

/// Qué pistas de audio leer: (juego, micrófono, voces). OBS: 1 mezcla, 2 juego, 3 micrófono,
/// 4 voces de Discord. Sin pistas separadas, el juego es la mezcla.
pub fn pistas_a_leer(pistas: usize) -> Vec<usize> {
    match pistas {
        0 => vec![],
        1 | 2 => vec![0],
        3 => vec![1, 2],
        _ => vec![1, 2, 3],
    }
}

/// Argumentos de ffmpeg: audio por `pipe:1`, video a `NUL` (los filtros escriben en stderr).
pub fn argumentos(video: &Path, pistas: usize, av1: bool, gpu: bool) -> Vec<std::ffi::OsString> {
    let mut v: Vec<std::ffi::OsString> = ["-hide_banner", "-nostdin", "-nostats"]
        .map(Into::into)
        .into();
    if gpu {
        v.extend(["-hwaccel".into(), super::revision::HWACCEL.into()]);
        if av1 {
            // El decodificador nativo (el de dav1d no usa la GPU).
            v.extend(["-c:v".into(), "av1".into()]);
        }
    }
    v.extend(["-skip_frame".into(), "nokey".into(), "-i".into()]);
    v.push(video.into());
    let leer = pistas_a_leer(pistas);
    let fmt = format!("aformat=sample_fmts=flt:sample_rates={HZ}:channel_layouts=mono");
    let mut g = String::new();
    for (k, p) in leer.iter().enumerate() {
        g.push_str(&format!("[0:a:{p}]{fmt}[p{k}];"));
    }
    match leer.len() {
        0 => {}
        1 => g.push_str("[p0]anull[a];"),
        n => {
            for k in 0..n {
                g.push_str(&format!("[p{k}]"));
            }
            g.push_str(&format!("amerge=inputs={n}[a];"));
        }
    }
    // Rama 1: imagen entera. Rama 2: franja izquierda (YDIF = cambio con el anterior), para
    // reconocer el menú de pausa.
    g.push_str(
        "[0:v]scale=64:36:flags=area,format=gray,split=2[g0][g1];\
         [g0]blackdetect=d=1:pic_th=0.9:pix_th=0.08,\
         scdet=threshold=8,signalstats,metadata=mode=print:key=lavfi.scd.mafd,\
         metadata=mode=print:key=lavfi.scd.score,\
         metadata=mode=print:key=lavfi.signalstats.YAVG[v];\
         [g1]crop=16:36:0:0,signalstats,metadata=mode=print:key=lavfi.signalstats.YDIF[vi]",
    );
    v.extend(["-filter_complex".into(), g.into()]);
    if !leer.is_empty() {
        v.extend(["-map", "[a]", "-f", "f32le", "pipe:1"].map(Into::into));
    }
    v.extend(["-map", "[v]", "-f", "null", "NUL"].map(Into::into));
    v.extend(["-map", "[vi]", "-f", "null", "NUL"].map(Into::into));
    v
}

/// Acumula bloques de 100 ms y segundos a partir de muestras intercaladas.
#[derive(Debug)]
pub struct Medidor {
    canales: usize,
    energia: Vec<f64>,
    en_bloque: usize,
    bloques: Vec<Vec<f64>>,
    pub segundos: Vec<Vec<Nivel>>,
    /// Envolvente en dB por bloque del juego y del micrófono (para el eco).
    envolvente: [Vec<f64>; 2],
}

impl Medidor {
    pub fn nuevo(canales: usize) -> Medidor {
        Medidor {
            canales,
            energia: vec![0.0; canales],
            en_bloque: 0,
            bloques: vec![Vec::with_capacity(10); canales],
            segundos: vec![Vec::new(); canales],
            envolvente: [Vec::new(), Vec::new()],
        }
    }

    /// Un marco (una muestra por canal).
    pub fn marco(&mut self, m: &[f32]) {
        for (e, x) in self.energia.iter_mut().zip(m) {
            *e += f64::from(*x) * f64::from(*x);
        }
        self.en_bloque += 1;
        if self.en_bloque == BLOQUE {
            self.cerrar_bloque();
        }
    }

    fn cerrar_bloque(&mut self) {
        if self.en_bloque == 0 {
            return;
        }
        for c in 0..self.canales {
            let media = self.energia[c] / self.en_bloque as f64;
            self.bloques[c].push(media);
            if c < 2 && self.canales >= 2 {
                self.envolvente[c].push(db_envolvente(media));
            }
            self.energia[c] = 0.0;
        }
        self.en_bloque = 0;
        if self.bloques[0].len() == 10 {
            self.cerrar_segundo();
        }
    }

    fn cerrar_segundo(&mut self) {
        for c in 0..self.canales {
            let b = std::mem::take(&mut self.bloques[c]);
            if b.is_empty() {
                continue;
            }
            let media = b.iter().sum::<f64>() / b.len() as f64;
            let max = b.iter().copied().fold(0.0, f64::max);
            self.segundos[c].push(Nivel {
                rms: db(media),
                pico: db(max),
            });
        }
    }

    /// Niveles por segundo de cada canal y el eco por segundo (vacío con un solo canal):
    /// el parecido entre micrófono (canal 1) y juego (canal 0) en una ventana de 5 s
    /// (con menos, dos voces distintas llegan a parecerse por casualidad).
    pub fn terminar(mut self) -> (Vec<Vec<Nivel>>, Vec<f32>) {
        self.cerrar_bloque();
        if !self.bloques[0].is_empty() {
            self.cerrar_segundo();
        }
        let [j, m] = &self.envolvente;
        let n = j.len().min(m.len());
        let eco = if self.canales >= 2 {
            (0..self.segundos[0].len())
                .map(|s| {
                    let (a, z) = ((s * 10).saturating_sub(20), ((s + 3) * 10).min(n));
                    if z <= a {
                        0.0
                    } else {
                        parecido(&m[a..z], &j[a..z], 3) as f32
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        (self.segundos, eco)
    }
}

fn db(energia: f64) -> f32 {
    if energia <= 1e-9 {
        SILENCIO_DB
    } else {
        ((10.0 * energia.log10()) as f32).max(SILENCIO_DB)
    }
}

/// dB de un bloque para comparar envolventes (suelo en −70: por debajo es silencio).
pub fn db_envolvente(energia: f64) -> f64 {
    (10.0 * energia.max(1e-12).log10()).max(-70.0)
}

/// Correlación de Pearson entre `x[k]` e `y[k + d]`; 0 si hay pocos puntos o alguna es plana.
fn pearson_desfase(x: &[f64], y: &[f64], d: i64) -> f64 {
    let n = x.len().min(y.len()) as i64;
    let (a, z) = ((-d).max(0), (n - d).min(n));
    if z - a < 10 {
        return 0.0;
    }
    let par = |k: i64| (x[k as usize], y[(k + d) as usize]);
    let m = (z - a) as f64;
    let (sx, sy) = (a..z)
        .map(par)
        .fold((0.0, 0.0), |(p, q), (u, v)| (p + u, q + v));
    let (mx, my) = (sx / m, sy / m);
    let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
    for (u, v) in (a..z).map(par) {
        let (p, q) = (u - mx, v - my);
        sxy += p * q;
        sxx += p * p;
        syy += q * q;
    }
    if sxx < 1e-6 || syy < 1e-6 {
        return 0.0;
    }
    sxy / (sxx * syy).sqrt()
}

/// Cuánto se parecen dos envolventes en dB (la mejor correlación con un desfase de hasta
/// `desfase` bloques, mínimo 0). Cerca de 1: el micrófono está oyendo el juego.
pub fn parecido(x: &[f64], y: &[f64], desfase: i64) -> f64 {
    (-desfase..=desfase)
        .map(|d| pearson_desfase(x, y, d))
        .fold(0.0, f64::max)
}

/// Lee las líneas de stderr de los filtros de video.
#[derive(Debug, Default)]
pub struct LectorVideo {
    pub claves: Vec<Clave>,
    pub negro: Vec<(f32, f32)>,
    t: Option<f32>,
}

impl LectorVideo {
    pub fn linea(&mut self, l: &str) {
        let valor = |clave: &str| -> Option<f32> {
            let i = l.find(clave)? + clave.len();
            l[i..].split_whitespace().next()?.parse().ok()
        };
        if let Some(t) = valor("pts_time:") {
            self.t = Some(t);
            // Las dos ramas imprimen cada fotograma por separado y una puede ir un poco por
            // detrás: se busca el fotograma entre los últimos y, si no está, se inserta en orden.
            if self.buscar(t).is_none() {
                let i = self.claves.partition_point(|c| c.t < t);
                self.claves.insert(
                    i,
                    Clave {
                        t,
                        ..Clave::default()
                    },
                );
            }
            return;
        }
        if let (Some(a), Some(b)) = (valor("black_start:"), valor("black_end:")) {
            self.negro.push((a, b));
            return;
        }
        let Some(i) = self.t.and_then(|t| self.buscar(t)) else {
            return;
        };
        let c = &mut self.claves[i];
        if let Some(x) = valor("lavfi.scd.mafd=") {
            c.mafd = x;
        } else if let Some(x) = valor("lavfi.scd.score=") {
            c.corte = x;
        } else if let Some(x) = valor("lavfi.signalstats.YAVG=") {
            c.luz = x;
        } else if let Some(x) = valor("lavfi.signalstats.YDIF=") {
            c.izq = x;
        }
    }

    fn buscar(&self, t: f32) -> Option<usize> {
        let n = self.claves.len();
        (n.saturating_sub(16)..n)
            .rev()
            .find(|&i| self.claves[i].t == t)
    }
}

/// Analiza la grabación entera. `progreso(segundo)` se llama cada ~10 min de partida.
pub fn analizar(ff: &Path, video: &Path, progreso: &mut dyn FnMut(f64)) -> Result<Senales, String> {
    let info = super::info(ff, video);
    let duracion = crate::comprimir::duracion_de(&info).ok_or("could not read the duration")?;
    let pistas = info
        .lines()
        .filter(|l| l.trim_start().starts_with("Stream #") && l.contains(": Audio:"))
        .count();
    let av1 = info.lines().any(|l| l.contains(": Video: av1"));
    let mut ultimo = String::new();
    for gpu in [true, false] {
        match una_pasada(ff, video, pistas, av1, gpu, progreso) {
            Ok((juego, micro, voces, eco, claves, negro)) if !juego.is_empty() || pistas == 0 => {
                return Ok(Senales {
                    duracion,
                    pistas,
                    juego,
                    micro,
                    voces,
                    eco,
                    claves,
                    negro,
                });
            }
            Ok(_) => ultimo = "ffmpeg returned no audio".into(),
            Err(e) => ultimo = e,
        }
    }
    Err(ultimo)
}

type Pasada = (
    Vec<Nivel>,
    Vec<Nivel>,
    Vec<Nivel>,
    Vec<f32>,
    Vec<Clave>,
    Vec<(f32, f32)>,
);

fn una_pasada(
    ff: &Path,
    video: &Path,
    pistas: usize,
    av1: bool,
    gpu: bool,
    progreso: &mut dyn FnMut(f64),
) -> Result<Pasada, String> {
    let mut hijo = Command::new(ff)
        .args(argumentos(video, pistas, av1, gpu))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags_sin_ventana()
        .spawn()
        .map_err(|e| format!("could not run ffmpeg: {e}"))?;
    let stderr = hijo.stderr.take().ok_or("no stderr")?;
    let lector = std::thread::spawn(move || {
        let mut v = LectorVideo::default();
        let mut errores = Vec::new();
        for l in BufReader::new(stderr).lines().map_while(Result::ok) {
            if l.contains("rror") && !l.contains("UDTA") {
                errores.push(l.clone());
            }
            v.linea(&l);
        }
        (v, errores)
    });
    let canales = pistas_a_leer(pistas).len();
    let mut medidor = Medidor::nuevo(canales.max(1));
    if canales > 0 {
        let mut salida = BufReader::with_capacity(1 << 20, hijo.stdout.take().ok_or("no stdout")?);
        let marco = canales * 4;
        let mut buf = vec![0u8; marco * BLOQUE * 10];
        let mut m = vec![0f32; canales];
        let mut resto = 0usize;
        let mut siguiente_aviso = 600.0;
        loop {
            let n = salida
                .read(&mut buf[resto..])
                .map_err(|e| format!("audio pipe: {e}"))?;
            if n == 0 {
                break;
            }
            let total = resto + n;
            let completos = total / marco * marco;
            for f in buf[..completos].chunks_exact(marco) {
                for (c, x) in m.iter_mut().enumerate() {
                    let b = &f[c * 4..c * 4 + 4];
                    *x = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                }
                medidor.marco(&m);
            }
            buf.copy_within(completos..total, 0);
            resto = total - completos;
            let hecho = medidor.segundos[0].len() as f64;
            if hecho >= siguiente_aviso {
                progreso(hecho);
                siguiente_aviso += 600.0;
            }
        }
    } else {
        let _ = std::io::copy(
            &mut hijo.stdout.take().ok_or("no stdout")?,
            &mut std::io::sink(),
        );
    }
    let estado = hijo.wait().map_err(|e| e.to_string())?;
    let (v, errores) = lector.join().map_err(|_| "stderr reader failed")?;
    if !estado.success() {
        return Err(errores
            .last()
            .cloned()
            .unwrap_or_else(|| format!("ffmpeg exited with {estado}")));
    }
    let (niveles, eco) = medidor.terminar();
    let mut s = niveles.into_iter();
    let mut siguiente = || {
        if canales == 0 {
            Vec::new()
        } else {
            s.next().unwrap_or_default()
        }
    };
    let juego = siguiente();
    let micro = siguiente();
    let voces = siguiente();
    Ok((juego, micro, voces, eco, v.claves, v.negro))
}

/// Señales en caché (`<trabajo>\<nombre>\senales.tsv`) o recién medidas.
pub fn cargar_o_analizar(
    ff: &Path,
    video: &Path,
    carpeta: &Path,
    forzar: bool,
    progreso: &mut dyn FnMut(f64),
) -> Result<(Senales, bool), String> {
    let cache = carpeta.join("senales.tsv");
    if !forzar {
        if let Some(s) = std::fs::read_to_string(&cache)
            .ok()
            .and_then(|t| Senales::leer(&t))
        {
            return Ok((s, true));
        }
    }
    let s = analizar(ff, video, progreso)?;
    std::fs::create_dir_all(carpeta).map_err(|e| e.to_string())?;
    let tmp = cache.with_extension("tmp");
    std::fs::File::create(&tmp)
        .and_then(|mut f| f.write_all(s.escribir().as_bytes()))
        .and_then(|()| std::fs::rename(&tmp, &cache))
        .map_err(|e| format!("{}: {e}", cache.display()))?;
    Ok((s, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mide_bloques_y_segundos() {
        let mut m = Medidor::nuevo(2);
        // 1 s: canal 0 a amplitud 0,1 (−20 dB), canal 1 en silencio; luego 0,5 s fuerte.
        for _ in 0..HZ {
            m.marco(&[0.1, 0.0]);
        }
        for _ in 0..HZ / 2 {
            m.marco(&[1.0, 0.0]);
        }
        let (s, eco) = m.terminar();
        assert_eq!(s[0].len(), 2);
        assert!((s[0][0].rms + 20.0).abs() < 0.01 && (s[0][0].pico + 20.0).abs() < 0.01);
        assert!(s[0][1].pico.abs() < 0.01, "{:?}", s[0][1]);
        assert_eq!(s[1][0], Nivel::default());
        // Micrófono en silencio: nada que se parezca al juego.
        assert_eq!(eco, vec![0.0, 0.0]);
    }

    #[test]
    fn eco_del_juego_en_el_micro() {
        // 10 s de «diálogo» del juego (volumen que cambia cada 300 ms). En los 5 primeros el
        // micrófono lo oye 20 dB más bajo y 200 ms tarde; en los 5 siguientes hablas tú, con
        // otro ritmo.
        let mut m = Medidor::nuevo(2);
        // Niveles pseudoaleatorios que cambian cada `paso` muestras.
        let nivel = |semilla: u64, paso: usize, k: usize| {
            let mut x = semilla ^ (k / paso) as u64;
            for _ in 0..3 {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
            }
            (x % 1000) as f32 / 1000.0 * 0.6 + 0.005
        };
        let juego = |k: usize| nivel(0x9E37_79B9, 1200, k);
        let voz = |k: usize| nivel(0x85EB_CA6B, 1900, k);
        for k in 0..10 * HZ {
            let mic = if k < 5 * HZ {
                juego(k.saturating_sub(1600)) * 0.1
            } else {
                voz(k)
            };
            m.marco(&[juego(k), mic]);
        }
        let (_, eco) = m.terminar();
        assert_eq!(eco.len(), 10);
        assert!(eco[..3].iter().all(|&e| e > 0.8), "{eco:?}");
        assert!(eco[5..].iter().all(|&e| e < ECO), "{eco:?}");
        let s = Senales {
            eco,
            ..Senales::default()
        };
        assert!(s.es_eco(1) && !s.es_eco(8) && !s.es_eco(50));
    }

    #[test]
    fn lee_los_filtros_de_video() {
        let mut v = LectorVideo::default();
        for l in [
            "[Parsed_metadata_9 @ 0000] frame:0    pts:0       pts_time:0",
            "[Parsed_metadata_9 @ 0000] lavfi.scd.mafd=0.000",
            "[Parsed_metadata_10 @ 0000] frame:0    pts:0       pts_time:0",
            "[Parsed_metadata_10 @ 0000] lavfi.scd.score=0.000",
            "[Parsed_metadata_11 @ 0000] frame:0    pts:0       pts_time:0",
            "[Parsed_metadata_11 @ 0000] lavfi.signalstats.YAVG=55.8377",
            "[Parsed_metadata_9 @ 0000] frame:1    pts:120     pts_time:2",
            "[Parsed_metadata_9 @ 0000] lavfi.scd.mafd=12.5",
            "[Parsed_metadata_10 @ 0000] frame:1    pts:120     pts_time:2",
            "[Parsed_metadata_10 @ 0000] lavfi.scd.score=33.1",
            // La rama de la franja izquierda llega con retraso (fotograma 0 tras el 1).
            "[Parsed_metadata_14 @ 0000] frame:0    pts:0       pts_time:0",
            "[Parsed_metadata_14 @ 0000] lavfi.signalstats.YDIF=0.25",
            "[Parsed_metadata_14 @ 0000] frame:1    pts:120     pts_time:2",
            "[Parsed_metadata_14 @ 0000] lavfi.signalstats.YDIF=21.5",
            "[Parsed_blackdetect_2 @ 0000] black_start:10 black_end:20.5 black_duration:10.5",
        ] {
            v.linea(l);
        }
        assert_eq!(v.claves.len(), 2);
        assert_eq!(v.claves[0].luz, 55.8377);
        assert_eq!((v.claves[0].izq, v.claves[1].izq), (0.25, 21.5));
        assert_eq!(
            (v.claves[1].t, v.claves[1].mafd, v.claves[1].corte),
            (2.0, 12.5, 33.1)
        );
        assert_eq!(v.negro, vec![(10.0, 20.5)]);
    }

    #[test]
    fn ida_y_vuelta_del_tsv() {
        let s = Senales {
            duracion: 12.5,
            pistas: 5,
            juego: vec![
                Nivel {
                    rms: -30.0,
                    pico: -12.5
                };
                3
            ],
            micro: vec![
                Nivel {
                    rms: -50.0,
                    pico: -40.0
                };
                3
            ],
            voces: vec![Nivel::default(); 3],
            eco: vec![0.1, 0.9, 0.0],
            claves: vec![
                // Quieta, menú de pausa (panel izquierdo quieto) y juego normal.
                Clave {
                    t: 2.0,
                    mafd: 0.25,
                    corte: 40.0,
                    luz: 60.5,
                    izq: 30.0,
                },
                Clave {
                    t: 14.0,
                    mafd: 6.0,
                    corte: 1.0,
                    luz: 50.0,
                    izq: 0.3,
                },
                Clave {
                    t: 20.0,
                    mafd: 6.0,
                    corte: 1.0,
                    luz: 50.0,
                    izq: 25.0,
                },
            ],
            negro: vec![(4.0, 8.0)],
        };
        let t = s.escribir();
        assert_eq!(Senales::leer(&t), Some(s.clone()));
        assert!(Senales::leer("otra cosa").is_none());
        // Negro, quieto y pausa cuentan como imagen muerta; el juego no.
        assert!(s.imagen_muerta(5) && s.imagen_muerta(2) && s.imagen_muerta(14));
        assert!(!s.imagen_muerta(20));
        // Sin la franja medida (caché vieja) no se marca como pausa.
        let mut sin = s.clone();
        sin.claves[1].izq = f32::NAN;
        assert!(!sin.imagen_muerta(14));
        assert_eq!(s.corte_max(0.0, 3.0), 40.0);
        assert_eq!(s.corte_max(3.0, 9.0), 0.0);
    }

    #[test]
    fn arma_el_ffmpeg() {
        let a: Vec<String> = argumentos(Path::new("g.mp4"), 5, true, true)
            .iter()
            .map(|x| x.to_string_lossy().into_owned())
            .collect();
        let j = a.join(" ");
        assert!(
            j.contains(&format!(
                "-hwaccel {} -c:v av1 -skip_frame nokey -i g.mp4",
                super::super::revision::HWACCEL
            )),
            "{j}"
        );
        assert!(j.contains("[0:a:1]aformat") && j.contains("[0:a:3]aformat"));
        assert!(j.contains("[p0][p1][p2]amerge=inputs=3[a]"));
        assert!(j.ends_with("-map [a] -f f32le pipe:1 -map [v] -f null NUL -map [vi] -f null NUL"));
        assert!(j.contains("[g1]crop=16:36:0:0,signalstats"));
        let sin_gpu = argumentos(Path::new("g.mp4"), 1, false, false)
            .iter()
            .map(|x| x.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(!sin_gpu.contains("hwaccel") && sin_gpu.contains("[p0]anull[a]"));
        assert_eq!(pistas_a_leer(3), vec![1, 2]);
    }
}
