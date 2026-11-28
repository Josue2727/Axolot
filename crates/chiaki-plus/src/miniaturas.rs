// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Un cuadro de cada clip (o grabación) para verlo en Inicio, en Clips y en «Recientes»: la
//! miniatura ([`Medida::Miniatura`]) y la imagen grande de la portada ([`Medida::Portada`]).
//!
//! Lo saca ffmpeg (el mismo de [`crate::vertical::ffmpeg`]), sin ventana y a prioridad baja, de
//! unos segundos antes del final (lo último que pasó, no la pantalla de carga). Cada imagen se
//! llama según el clip y su hora: si el archivo cambia, el nombre también, y las que sobran se
//! borran con [`limpiar`].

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

/// De cuántos segundos antes del final se saca el cuadro.
const ANTES_DEL_FINAL: u32 = 8;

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
    format!("{:016x}-{}.jpg", fnv(&datos), m.letra())
}

/// ¿`nombre` es de los que hace [`nombre`]? (Para no borrar nunca otra cosa.)
fn es_nuestro(nombre: &str) -> bool {
    let Some(base) = nombre.strip_suffix(".jpg") else {
        return false;
    };
    let Some((hash, letra)) = base.split_once('-') else {
        return false;
    };
    hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit()) && matches!(letra, "m" | "p")
}

/// Los argumentos de ffmpeg para sacar un cuadro de `entrada` a `salida`: unos segundos antes
/// del final (`del_final`) o el primero.
fn argumentos(
    entrada: &Path,
    salida: &Path,
    m: Medida,
    del_final: bool,
) -> Vec<std::ffi::OsString> {
    let mut a: Vec<std::ffi::OsString> = ["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]
        .into_iter()
        .map(Into::into)
        .collect();
    if del_final {
        a.push("-sseof".into());
        a.push(format!("-{ANTES_DEL_FINAL}").into());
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
        // Nunca más grande que el video.
        format!("scale='min({},iw)':-2", m.ancho()),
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

/// Saca el cuadro de `entrada` a `salida` (un `.jpg`): primero de cerca del final y, si no se
/// puede (un archivo que no dice cuánto dura), del principio. Se escribe aparte y se cambia de
/// nombre al terminar, así nunca se ve una imagen a medias.
pub fn generar(ff: &Path, entrada: &Path, salida: &Path, m: Medida) -> Result<(), String> {
    if let Some(dir) = salida.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("could not create the folder: {e}"))?;
    }
    let parcial: PathBuf = salida.with_extension("parcial.jpg");
    let mut ultimo = String::new();
    for del_final in [true, false] {
        let _ = std::fs::remove_file(&parcial);
        match correr(ff, &argumentos(entrada, &parcial, m, del_final)) {
            Ok(()) if std::fs::metadata(&parcial).is_ok_and(|x| x.len() > 0) => {
                return std::fs::rename(&parcial, salida)
                    .map_err(|e| format!("could not save the image: {e}"));
            }
            Ok(()) => ultimo = "ffmpeg wrote no image".into(),
            Err(e) => ultimo = e,
        }
    }
    let _ = std::fs::remove_file(&parcial);
    Err(ultimo)
}

/// Deja en `carpeta` las `max` imágenes más nuevas (las demás eran de clips que ya no se ven o
/// que cambiaron). Solo toca las que hizo [`generar`].
pub fn limpiar(carpeta: &Path, max: usize) {
    let Ok(dir) = std::fs::read_dir(carpeta) else {
        return;
    };
    let mut nuestras: Vec<(std::time::SystemTime, PathBuf)> = dir
        .flatten()
        .filter(|e| es_nuestro(&e.file_name().to_string_lossy()))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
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

#[cfg(test)]
mod tests {
    use super::*;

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
            "settings.ini",
        ] {
            assert!(!es_nuestro(otro), "{otro}");
        }
        assert!(es_nuestro("0123456789abcdef-m.jpg"));
        assert!(es_nuestro("0123456789ABCDEF-p.jpg"));
    }

    #[test]
    fn los_argumentos_piden_un_cuadro_chico() {
        let a: Vec<String> = argumentos(
            Path::new("clip.mp4"),
            Path::new("x.jpg"),
            Medida::Miniatura,
            true,
        )
        .into_iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
        let i = a.iter().position(|x| x == "-sseof").unwrap();
        assert_eq!(a[i + 1], "-8");
        assert!(
            i < a.iter().position(|x| x == "-i").unwrap(),
            "-sseof va antes de -i"
        );
        assert!(a.contains(&"scale='min(480,iw)':-2".to_owned()));
        assert_eq!(a.last().unwrap(), "x.jpg");
        let sin: Vec<String> = argumentos(Path::new("c"), Path::new("s"), Medida::Portada, false)
            .into_iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        assert!(!sin.contains(&"-sseof".to_owned()));
        assert!(sin.contains(&"scale='min(1280,iw)':-2".to_owned()));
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
        limpiar(&dir, 2);
        let quedan: Vec<bool> = nombres.iter().map(|n| dir.join(n).is_file()).collect();
        assert_eq!(quedan, [false, false, false, true, true]);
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
        assert!(generar(&ff, &roto, &salida, Medida::Miniatura).is_err());
        assert!(!salida.exists() && !salida.with_extension("parcial.jpg").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
