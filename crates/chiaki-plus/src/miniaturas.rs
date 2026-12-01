// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Un cuadro de cada clip (o grabación) para verlo en Inicio, en Clips y en «Recientes»: la
//! miniatura ([`Medida::Miniatura`]) y la imagen grande de la portada ([`Medida::Portada`]).
//!
//! Lo saca ffmpeg (el mismo de [`crate::vertical::ffmpeg`]), sin ventana y a prioridad baja, de
//! unos segundos antes del final (lo último que pasó, no la pantalla de carga). Nunca un cuadro
//! negro: si el final está negro (la consola se durmió, se cortó la señal) se busca antes, y si
//! todo lo que se mira es negro no hay imagen ([`Fallo::Negro`]: se ve el dibujo de siempre).
//! Cada imagen se llama según el clip y su hora: si el archivo cambia, el nombre también, y las
//! que sobran (o las de otra [`VERSION`]) se borran con [`limpiar`].

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::vertical::SinVentana;

/// Qué imagen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Medida {
    /// Para las tarjetas de los clips y «Recientes».
    Miniatura,
    /// Para el fondo de la portada de Inicio.
    Portada,
}

impl Medida {
    /// El ancho de la imagen (el alto sale de la proporción del video).
    pub fn ancho(self) -> u32 {
        match self {
            Medida::Miniatura => 480,
            Medida::Portada => 1280,
        }
    }

    fn letra(self) -> char {
        match self {
            Medida::Miniatura => 'm',
            Medida::Portada => 'p',
        }
    }
}

/// Una parte del video donde se busca el cuadro.
#[derive(Clone, Copy, Debug)]
struct Ventana {
    /// Desde cuántos segundos antes del final (`None`: desde el principio).
    antes_del_final: Option<u32>,
    /// Cuántos segundos se miran (`None`: hasta el final).
    mirar: Option<u32>,
}

/// Dónde se busca un cuadro que no sea negro, en orden. Primero el final (lo último que pasó,
/// no la pantalla de carga); si ahí está negro, un poco antes y bastante antes; al último, el
/// principio (también para los archivos que no dicen cuánto duran). Cada una es corta, para que
/// un video largo y negro no tenga a ffmpeg decodificándolo entero.
const VENTANAS: [Ventana; 4] = [
    Ventana { antes_del_final: Some(8), mirar: None },
    Ventana { antes_del_final: Some(40), mirar: Some(8) },
    Ventana { antes_del_final: Some(150), mirar: Some(8) },
    Ventana { antes_del_final: None, mirar: Some(12) },
];

/// Un cuadro con el brillo medio (Y de 8 bits, rango de video) hasta esto cuenta como negro: el
/// negro es 16, y una escena oscura de verdad pasa de 30.
const NEGRO: u32 = 24;

/// Cuántos cuadros por segundo se miran al buscar uno que no sea negro.
const CUADROS_POR_SEGUNDO: u32 = 4;

/// Sube cuando cambia cómo se elige el cuadro: las imágenes de otra versión se borran (con
/// [`limpiar`]) y se vuelven a sacar. 2: sin cuadros negros.
const VERSION: u32 = 2;

/// Por qué no hay imagen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fallo {
    /// Todo lo que se miró del video es negro: no sirve de imagen.
    Negro,
    /// ffmpeg no pudo (archivo roto, sin video, se tardó demasiado…).
    Otro(String),
}

impl std::fmt::Display for Fallo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Fallo::Negro => f.write_str("the video is all black"),
            Fallo::Otro(e) => f.write_str(e),
        }
    }
}

/// Lo más que se espera a ffmpeg (un disco dormido o un archivo raro no lo deja colgado).
const ESPERA_MAXIMA: Duration = Duration::from_secs(20);

/// FNV-1a de 64 bits: da lo mismo en cada versión de Rust (el hash de la biblioteca estándar
/// puede cambiar entre versiones, y entonces se volverían a sacar todas).
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// El nombre de la imagen de `ruta` (modificado a la hora unix `hora`) en la carpeta de caché.
pub fn nombre(ruta: &Path, hora: i64, m: Medida) -> String {
    let mut datos = ruta.as_os_str().as_encoded_bytes().to_vec();
    datos.push(0);
    datos.extend_from_slice(&hora.to_le_bytes());
    format!("{:016x}-{}{VERSION}.jpg", fnv(&datos), m.letra())
}

/// Si `nombre` es de los que hace [`nombre`], su versión (las de antes de [`VERSION`] no la
/// llevan: 1). `None` si no es nuestro (para no borrar nunca otra cosa).
fn version_de(nombre: &str) -> Option<u32> {
    let base = nombre.strip_suffix(".jpg")?;
    let (hash, resto) = base.split_once('-')?;
    if hash.len() != 16 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let version = resto.strip_prefix('m').or_else(|| resto.strip_prefix('p'))?;
    if version.is_empty() {
        return Some(1);
    }
    if !version.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    version.parse().ok()
}

#[cfg(test)]
fn es_nuestro(nombre: &str) -> bool {
    version_de(nombre).is_some()
}

/// Los argumentos de ffmpeg para sacar de la ventana `v` de `entrada` a `salida` el primer
/// cuadro que no sea negro. Si no hay ninguno, ffmpeg termina bien sin escribir nada.
fn argumentos(entrada: &Path, salida: &Path, m: Medida, v: Ventana) -> Vec<std::ffi::OsString> {
    let mut a: Vec<std::ffi::OsString> = ["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]
        .into_iter()
        .map(Into::into)
        .collect();
    if let Some(s) = v.antes_del_final {
        a.push("-sseof".into());
        a.push(format!("-{s}").into());
    }
    if let Some(s) = v.mirar {
        a.push("-t".into());
        a.push(s.to_string().into());
    }
    a.push("-i".into());
    a.push(entrada.into());
    for x in [
        "-map".to_owned(),
        "0:v:0".to_owned(),
        "-frames:v".to_owned(),
        "1".to_owned(),
        "-an".to_owned(),
        "-threads".to_owned(),
        "1".to_owned(),
        "-vf".to_owned(),
        // Unos cuadros por segundo, el primero cuyo brillo medio no sea de negro, nunca más
        // grande que el video y en rango completo: así el codificador JPEG abre aunque no pase
        // ningún cuadro, y ffmpeg termina bien sin imagen en vez de con error.
        format!(
            "fps={CUADROS_POR_SEGUNDO},format=yuv420p,signalstats,\
             metadata=mode=select:key=lavfi.signalstats.YAVG:value={NEGRO}:function=greater,\
             scale='min({},iw)':-2:out_range=full,format=yuvj420p",
            m.ancho()
        ),
        "-q:v".to_owned(),
        "4".to_owned(),
    ] {
        a.push(x.into());
    }
    a.push(salida.into());
    a
}

/// Corre ffmpeg con `args`, como mucho [`ESPERA_MAXIMA`]. `Ok` si terminó bien.
fn correr(ff: &Path, args: &[std::ffi::OsString]) -> Result<(), String> {
    let mut hijo = Command::new(ff)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags_sin_ventana()
        .spawn()
        .map_err(|e| format!("could not start ffmpeg: {e}"))?;
    let desde = Instant::now();
    loop {
        match hijo.try_wait() {
            Ok(Some(estado)) if estado.success() => return Ok(()),
            Ok(Some(estado)) => return Err(format!("ffmpeg ended with {estado}")),
            Ok(None) if desde.elapsed() > ESPERA_MAXIMA => {
                let _ = hijo.kill();
                let _ = hijo.wait();
                return Err("ffmpeg took too long".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(e) => return Err(format!("could not wait for ffmpeg: {e}")),
        }
    }
}

/// Saca de `entrada` a `salida` (un `.jpg`) un cuadro que no sea negro, buscando en las
/// [`VENTANAS`] en orden. Si ffmpeg leyó el video y todo era negro: [`Fallo::Negro`]. Se escribe
/// aparte y se cambia de nombre al terminar, así nunca se ve una imagen a medias.
pub fn generar(ff: &Path, entrada: &Path, salida: &Path, m: Medida) -> Result<(), Fallo> {
    if let Some(dir) = salida.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| Fallo::Otro(format!("could not create the folder: {e}")))?;
    }
    let parcial: PathBuf = salida.with_extension("parcial.jpg");
    let mut negro = false;
    let mut error = None;
    for v in VENTANAS {
        let _ = std::fs::remove_file(&parcial);
        match correr(ff, &argumentos(entrada, &parcial, m, v)) {
            Ok(()) if std::fs::metadata(&parcial).is_ok_and(|x| x.len() > 0) => {
                return std::fs::rename(&parcial, salida)
                    .map_err(|e| Fallo::Otro(format!("could not save the image: {e}")));
            }
            Ok(()) => negro = true,
            Err(e) => error = Some(e),
        }
    }
    let _ = std::fs::remove_file(&parcial);
    Err(if negro {
        Fallo::Negro
    } else {
        Fallo::Otro(error.unwrap_or_else(|| "ffmpeg wrote no image".into()))
    })
}

/// Deja en `carpeta` las `max` imágenes más nuevas (las demás eran de clips que ya no se ven o
/// que cambiaron) y borra las de otra [`VERSION`]. Solo toca las que hizo [`generar`].
pub fn limpiar(carpeta: &Path, max: usize) {
    let Ok(dir) = std::fs::read_dir(carpeta) else {
        return;
    };
    let mut nuestras: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for e in dir.flatten() {
        match version_de(&e.file_name().to_string_lossy()) {
            Some(VERSION) => {
                if let Some(hora) = e.metadata().ok().and_then(|m| m.modified().ok()) {
                    nuestras.push((hora, e.path()));
                }
            }
            Some(_) => {
                if let Err(err) = std::fs::remove_file(e.path()) {
                    tracing::debug!("thumbnails: could not delete one from an old version: {err}");
                }
            }
            None => {}
        }
    }
    if nuestras.len() <= max {
        return;
    }
    nuestras.sort_by_key(|x| std::cmp::Reverse(x.0));
    for (_, ruta) in nuestras.into_iter().skip(max) {
        if let Err(e) = std::fs::remove_file(&ruta) {
            tracing::debug!("thumbnails: could not delete an old one: {e}");
        }
    }
}

/// Extra: carpeta de las fotos que saca el propio dispositivo (el visor de la capturadora, cada
/// tanto mientras se juega): la portada de Inicio sin depender de los clips.
pub fn carpeta_propias() -> PathBuf {
    crate::carpeta_datos().join("portadas")
}

fn prefijo_propia(id: &str) -> String {
    let seguro: String = id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("{seguro}-")
}

/// Extra: dónde va una foto nueva de `id` sacada a la hora `hora`. La hora va en el nombre:
/// gpui guarda las imágenes por ruta, y así la nueva se ve en vez de la de antes.
pub fn ruta_propia_nueva(carpeta: &Path, id: &str, hora: i64) -> PathBuf {
    carpeta.join(format!("{}{hora}.jpg", prefijo_propia(id)))
}

/// Las fotos de `id` en `carpeta`, de la más nueva a la más vieja.
fn propias(carpeta: &Path, id: &str) -> Vec<(i64, PathBuf)> {
    let pre = prefijo_propia(id);
    let Ok(entradas) = std::fs::read_dir(carpeta) else {
        return Vec::new();
    };
    let mut v: Vec<(i64, PathBuf)> = entradas
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().into_string().ok()?;
            let hora = n.strip_prefix(&pre)?.strip_suffix(".jpg")?.parse().ok()?;
            Some((hora, e.path()))
        })
        .collect();
    v.sort_by_key(|e| std::cmp::Reverse(e.0));
    v
}

/// Extra: la foto más nueva que sacó `id` (que no esté vacía).
pub fn propia(carpeta: &Path, id: &str) -> Option<PathBuf> {
    propias(carpeta, id)
        .into_iter()
        .map(|(_, p)| p)
        .find(|p| std::fs::metadata(p).is_ok_and(|m| m.len() > 0))
}

/// Extra: borra las fotos viejas de `id` y deja las `dejar` más nuevas (la anterior queda un
/// rato, por si la ventana todavía la está mostrando).
pub fn limpiar_propias(carpeta: &Path, id: &str, dejar: usize) {
    for (_, p) in propias(carpeta, id).into_iter().skip(dejar) {
        if let Err(e) = std::fs::remove_file(&p) {
            tracing::debug!("thumbnails: could not delete an old cover: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Extra: la foto propia más nueva de cada dispositivo, sin mezclar ids.
    #[test]
    fn fotos_propias_por_dispositivo() {
        let carpeta = std::env::temp_dir().join(format!("axolot-propias-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&carpeta);
        std::fs::create_dir_all(&carpeta).unwrap();
        assert_eq!(propia(&carpeta, "captura"), None);
        for (id, hora) in [("captura", 10), ("captura", 30), ("captura", 20), ("xbox:AB", 40)] {
            std::fs::write(ruta_propia_nueva(&carpeta, id, hora), b"jpg").unwrap();
        }
        // Una vacía (a medio escribir) no cuenta; tampoco lo que no es nuestro.
        std::fs::write(ruta_propia_nueva(&carpeta, "captura", 50), b"").unwrap();
        std::fs::write(carpeta.join("captura-x.jpg"), b"jpg").unwrap();
        let nombre = |p: Option<PathBuf>| p.unwrap().file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(nombre(propia(&carpeta, "captura")), "captura-30.jpg");
        assert_eq!(nombre(propia(&carpeta, "xbox:AB")), "xbox_AB-40.jpg");
        limpiar_propias(&carpeta, "captura", 2);
        assert!(!ruta_propia_nueva(&carpeta, "captura", 10).exists());
        assert!(!ruta_propia_nueva(&carpeta, "captura", 20).exists());
        assert!(ruta_propia_nueva(&carpeta, "captura", 30).exists());
        assert!(ruta_propia_nueva(&carpeta, "xbox:AB", 40).exists(), "otro dispositivo");
        assert!(carpeta.join("captura-x.jpg").exists());
        let _ = std::fs::remove_dir_all(&carpeta);
    }

    #[test]
    fn el_nombre_cambia_con_el_clip_y_la_hora() {
        let a = nombre(Path::new("C:/Clips/a.mp4"), 100, Medida::Miniatura);
        assert_eq!(
            a,
            nombre(Path::new("C:/Clips/a.mp4"), 100, Medida::Miniatura)
        );
        assert_ne!(
            a,
            nombre(Path::new("C:/Clips/b.mp4"), 100, Medida::Miniatura)
        );
        assert_ne!(
            a,
            nombre(Path::new("C:/Clips/a.mp4"), 101, Medida::Miniatura)
        );
        assert_ne!(a, nombre(Path::new("C:/Clips/a.mp4"), 100, Medida::Portada));
        assert!(es_nuestro(&a), "{a}");
        assert!(es_nuestro(&nombre(Path::new("x"), 0, Medida::Portada)));
    }

    #[test]
    fn el_nombre_no_cambia_entre_versiones() {
        // FNV-1a de 64 bits conocido: "a" → af63dc4c8601ec8c.
        assert_eq!(fnv(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv(b""), 0xcbf2_9ce4_8422_2325);
    }

    #[test]
    fn solo_se_borran_las_nuestras() {
        for otro in [
            "foto.jpg",
            "0123456789abcdef-m.png",
            "0123456789abcdef-x.jpg",
            "0123456789abcdeg-m.jpg",
            "0123456789abcdef-m.parcial.jpg",
            "0123456789abcdef-m2.parcial.jpg",
            "0123456789abcdef-mx.jpg",
            "settings.ini",
        ] {
            assert!(!es_nuestro(otro), "{otro}");
        }
        assert!(es_nuestro("0123456789abcdef-m.jpg"));
        assert!(es_nuestro("0123456789ABCDEF-p.jpg"));
        // Las de antes no llevan versión; las de ahora, sí.
        assert_eq!(version_de("0123456789abcdef-m.jpg"), Some(1));
        assert_eq!(version_de("0123456789abcdef-p2.jpg"), Some(2));
        assert_eq!(
            version_de(&nombre(Path::new("a.mp4"), 1, Medida::Miniatura)),
            Some(VERSION)
        );
    }

    #[test]
    fn los_argumentos_piden_un_cuadro_chico() {
        let texto = |a: Vec<std::ffi::OsString>| -> Vec<String> {
            a.into_iter().map(|s| s.to_string_lossy().into_owned()).collect()
        };
        let a = texto(argumentos(
            Path::new("clip.mp4"),
            Path::new("x.jpg"),
            Medida::Miniatura,
            VENTANAS[0],
        ));
        let i = a.iter().position(|x| x == "-sseof").unwrap();
        assert_eq!(a[i + 1], "-8");
        assert!(i < a.iter().position(|x| x == "-i").unwrap(), "-sseof va antes de -i");
        assert!(!a.contains(&"-t".to_owned()), "el final se mira hasta el final");
        let vf = &a[a.iter().position(|x| x == "-vf").unwrap() + 1];
        assert!(vf.contains("scale='min(480,iw)':-2"), "{vf}");
        assert!(
            vf.contains("signalstats") && vf.contains("value=24:function=greater"),
            "solo un cuadro que no sea negro: {vf}"
        );
        assert!(vf.ends_with("format=yuvj420p"), "{vf}");
        assert!(!vf.contains(char::is_whitespace), "{vf}");
        assert_eq!(a.last().unwrap(), "x.jpg");

        let antes = texto(argumentos(Path::new("c"), Path::new("s"), Medida::Portada, VENTANAS[1]));
        let t = antes.iter().position(|x| x == "-t").unwrap();
        assert!(t < antes.iter().position(|x| x == "-i").unwrap(), "-t va antes de -i");

        let inicio = texto(argumentos(Path::new("c"), Path::new("s"), Medida::Portada, VENTANAS[3]));
        assert!(!inicio.contains(&"-sseof".to_owned()));
        assert!(inicio.iter().any(|x| x.contains("scale='min(1280,iw)':-2")));
    }

    #[test]
    fn limpiar_deja_las_mas_nuevas() {
        let dir = std::env::temp_dir().join(format!("axolot-miniaturas-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut nombres = Vec::new();
        for i in 0..5i64 {
            let n = nombre(Path::new("clip"), i, Medida::Miniatura);
            let ruta = dir.join(&n);
            std::fs::write(&ruta, b"x").unwrap();
            let hora = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_000 + i as u64);
            std::fs::File::options()
                .write(true)
                .open(&ruta)
                .unwrap()
                .set_modified(hora)
                .unwrap();
            nombres.push(n);
        }
        std::fs::write(dir.join("otra.jpg"), b"x").unwrap();
        // Una de antes (sin versión): se borra aunque sea la más nueva.
        let vieja = dir.join("0123456789abcdef-m.jpg");
        std::fs::write(&vieja, b"x").unwrap();
        limpiar(&dir, 2);
        let quedan: Vec<bool> = nombres.iter().map(|n| dir.join(n).is_file()).collect();
        assert_eq!(quedan, [false, false, false, true, true]);
        assert!(!vieja.exists(), "las de otra versión se borran");
        assert!(
            dir.join("otra.jpg").is_file(),
            "lo que no es nuestro no se toca"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Con el ffmpeg del equipo: arma un video de prueba y le saca las dos imágenes.
    #[test]
    #[ignore = "necesita ffmpeg"]
    fn saca_un_cuadro_de_verdad() {
        let ff = crate::vertical::ffmpeg().expect("ffmpeg");
        let dir = std::env::temp_dir().join(format!("axolot-cuadro-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let video = dir.join("prueba.mp4");
        let ok = Command::new(&ff)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
            ])
            .arg("testsrc=duration=12:size=1920x1080:rate=30")
            .args(["-c:v", "mpeg4", "-q:v", "5"])
            .arg(&video)
            .status()
            .unwrap();
        assert!(ok.success());
        for m in [Medida::Miniatura, Medida::Portada] {
            let salida = dir.join(nombre(&video, 1, m));
            generar(&ff, &video, &salida, m).unwrap();
            assert!(salida.is_file());
            assert!(!salida.with_extension("parcial.jpg").exists());
        }
        // Un archivo que no es video: error, y nada a medias.
        let roto = dir.join("roto.mp4");
        std::fs::write(&roto, b"no soy un video").unwrap();
        let salida = dir.join(nombre(&roto, 1, Medida::Miniatura));
        assert!(matches!(
            generar(&ff, &roto, &salida, Medida::Miniatura),
            Err(Fallo::Otro(_))
        ));
        assert!(!salida.exists() && !salida.with_extension("parcial.jpg").exists());

        let armar = |nombre: &str, filtro: &str| {
            let video = dir.join(nombre);
            let ok = Command::new(&ff)
                .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i"])
                .arg(filtro)
                .args(["-c:v", "mpeg4", "-q:v", "5"])
                .arg(&video)
                .status()
                .unwrap();
            assert!(ok.success(), "{filtro}");
            video
        };
        // Juego y después un minuto negro (la consola se durmió): la imagen es del juego.
        let final_negro = armar(
            "final-negro.mp4",
            "testsrc=duration=5:size=640x360:rate=30[a];\
             color=black:duration=60:size=640x360:rate=30[b];[a][b]concat=n=2:v=1",
        );
        let salida = dir.join(nombre(&final_negro, 1, Medida::Miniatura));
        generar(&ff, &final_negro, &salida, Medida::Miniatura).unwrap();
        assert!(brillo(&ff, &salida) > f64::from(NEGRO), "la imagen no es negra");

        // Todo negro: no hay imagen.
        let negro = armar("negro.mp4", "color=black:duration=20:size=640x360:rate=30");
        let salida = dir.join(nombre(&negro, 1, Medida::Miniatura));
        assert_eq!(
            generar(&ff, &negro, &salida, Medida::Miniatura),
            Err(Fallo::Negro)
        );
        assert!(!salida.exists() && !salida.with_extension("parcial.jpg").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// El brillo medio (Y) de una imagen, con ffmpeg.
    fn brillo(ff: &Path, imagen: &Path) -> f64 {
        let salida = Command::new(ff)
            .args(["-hide_banner", "-i"])
            .arg(imagen)
            .args([
                "-vf",
                "format=yuv420p,signalstats,metadata=print:key=lavfi.signalstats.YAVG",
                "-f",
                "null",
                "-",
            ])
            .output()
            .unwrap();
        let texto = String::from_utf8_lossy(&salida.stderr);
        texto
            .lines()
            .find_map(|l| l.split("lavfi.signalstats.YAVG=").nth(1))
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or_else(|| panic!("sin YAVG: {texto}"))
    }
}
