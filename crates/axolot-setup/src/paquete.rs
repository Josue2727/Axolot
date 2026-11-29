//! El paquete: los archivos de Axolot comprimidos (deflate) y pegados al final del propio
//! instalador, con un pie de 40 bytes:
//!
//! ```text
//! [instalador sin paquete][deflate(entradas)][MAGIA 8][inicio u64][largo u64][total u64][crc u32][n u32]
//! ```
//!
//! Cada entrada es `u16 largo de la ruta | ruta UTF-8 con '/' | u64 tamaño | bytes`; una ruta de
//! largo 0 cierra la lista. `total` y `crc` son del contenido sin comprimir (rutas incluidas),
//! así que un instalador cortado o dañado se detecta antes de tocar la instalación.
//!
//! Extra (plus): la actualización liviana (`--ligero`) lleva, en vez de los bytes de los archivos
//! que no cambian de una versión a otra (FFmpeg, SDL3), entradas «reutilizar»: el tamaño con el
//! bit [`REUSO`] y la SHA-256 del archivo (`u16 | ruta | u64 tamaño|REUSO | [u8; 32]`), todas al
//! principio. Al instalar se usa el que ya está en la carpeta si es el mismo; si no, nada.
//! El instalador completo no lleva ninguna: es el mismo formato de siempre.

use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use sha2::{Digest, Sha256};

pub const MAGIA: &[u8; 8] = b"AXOLOTPK";
pub const PIE: u64 = 40;
/// Extra (plus): en el tamaño de una entrada, «no viene: se reutiliza el instalado».
pub const REUSO: u64 = 1 << 63;

/// Extra (plus): un archivo que la actualización liviana no trae y usa del que está instalado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reuso {
    pub ruta: String,
    pub tam: u64,
    pub sha256: [u8; 32],
}

/// SHA-256 de un archivo.
pub fn sha256_de(ruta: &Path) -> io::Result<[u8; 32]> {
    let mut f = File::open(ruta)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().into())
}

/// Datos del pie.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pie {
    /// Dónde empieza el paquete = tamaño del instalador sin paquete.
    pub inicio: u64,
    pub largo: u64,
    pub total: u64,
    pub crc: u32,
    pub archivos: u32,
}

impl Pie {
    fn bytes(&self) -> [u8; PIE as usize] {
        let mut b = [0u8; PIE as usize];
        b[..8].copy_from_slice(MAGIA);
        b[8..16].copy_from_slice(&self.inicio.to_le_bytes());
        b[16..24].copy_from_slice(&self.largo.to_le_bytes());
        b[24..32].copy_from_slice(&self.total.to_le_bytes());
        b[32..36].copy_from_slice(&self.crc.to_le_bytes());
        b[36..40].copy_from_slice(&self.archivos.to_le_bytes());
        b
    }

    fn de(b: &[u8; PIE as usize]) -> Option<Pie> {
        if &b[..8] != MAGIA {
            return None;
        }
        let u64_en = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap_or([0; 8]));
        let u32_en = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap_or([0; 4]));
        Some(Pie {
            inicio: u64_en(8),
            largo: u64_en(16),
            total: u64_en(24),
            crc: u32_en(32),
            archivos: u32_en(36),
        })
    }
}

/// Lee el pie de un ejecutable. `Ok(None)` = no lleva paquete.
pub fn pie_de(exe: &Path) -> io::Result<Option<Pie>> {
    let mut f = File::open(exe)?;
    let tam = f.metadata()?.len();
    if tam < PIE {
        return Ok(None);
    }
    f.seek(SeekFrom::Start(tam - PIE))?;
    let mut b = [0u8; PIE as usize];
    f.read_exact(&mut b)?;
    Ok(Pie::de(&b).filter(|p| p.inicio.checked_add(p.largo) == Some(tam - PIE)))
}

/// Tamaño del instalador sin paquete (para copiarlo como desinstalador o empaquetar otra vez).
pub fn largo_sin_paquete(exe: &Path) -> io::Result<u64> {
    Ok(match pie_de(exe)? {
        Some(p) => p.inicio,
        None => fs::metadata(exe)?.len(),
    })
}

/// Copia `exe` sin su paquete a `destino`.
pub fn copiar_sin_paquete(exe: &Path, destino: &Path) -> io::Result<()> {
    let largo = largo_sin_paquete(exe)?;
    let mut entrada = File::open(exe)?.take(largo);
    let mut salida = BufWriter::new(File::create(destino)?);
    io::copy(&mut entrada, &mut salida)?;
    salida.flush()
}

/// Ruta relativa segura: sin raíz, sin unidad y sin `..` (nada puede salir de la carpeta).
pub fn ruta_segura(ruta: &str) -> Option<PathBuf> {
    if ruta.is_empty() || ruta.contains('\\') || ruta.contains(':') {
        return None;
    }
    let p = Path::new(ruta);
    let mut limpia = PathBuf::new();
    for c in p.components() {
        match c {
            Component::Normal(x) => limpia.push(x),
            _ => return None,
        }
    }
    (!limpia.as_os_str().is_empty()).then_some(limpia)
}

/// Archivos de una carpeta (rutas relativas con '/'), en orden estable.
pub fn listar(carpeta: &Path) -> io::Result<Vec<String>> {
    fn recorrer(base: &Path, dir: &Path, out: &mut Vec<String>) -> io::Result<()> {
        let mut entradas: Vec<_> = fs::read_dir(dir)?.collect::<Result<_, _>>()?;
        entradas.sort_by_key(|e| e.file_name());
        for e in entradas {
            let p = e.path();
            if e.file_type()?.is_dir() {
                recorrer(base, &p, out)?;
            } else {
                let rel = p.strip_prefix(base).map_err(io::Error::other)?;
                let texto = rel
                    .to_str()
                    .ok_or_else(|| io::Error::other(format!("non UTF-8 path: {}", rel.display())))?
                    .replace('\\', "/");
                out.push(texto);
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    recorrer(carpeta, carpeta, &mut out)?;
    Ok(out)
}

/// Escribe y cuenta lo que pasa (para el CRC y el total sin comprimir).
struct Contador<W: Write> {
    dentro: W,
    crc: crc32fast::Hasher,
    total: u64,
}

impl<W: Write> Write for Contador<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.dentro.write(buf)?;
        self.crc.update(&buf[..n]);
        self.total += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.dentro.flush()
    }
}

/// Crea `salida` = `stub` (sin paquete) + los archivos de `carpeta` comprimidos + pie.
pub fn empaquetar(stub: &Path, carpeta: &Path, salida: &Path) -> io::Result<Pie> {
    empaquetar_con(stub, carpeta, salida, &[])
}

/// Extra (plus): como [`empaquetar`], pero los archivos de `reutilizar` (rutas de `carpeta` con
/// '/') van como entradas «reutilizar» (la actualización liviana).
pub fn empaquetar_con(
    stub: &Path,
    carpeta: &Path,
    salida: &Path,
    reutilizar: &[String],
) -> io::Result<Pie> {
    let mut archivos = listar(carpeta)?;
    if archivos.is_empty() {
        return Err(io::Error::other(format!("{} is empty", carpeta.display())));
    }
    let mut reusos = Vec::new();
    for r in reutilizar {
        let Some(i) = archivos.iter().position(|a| a == r) else {
            return Err(io::Error::other(format!("{r} is not in {}", carpeta.display())));
        };
        archivos.remove(i);
        let ruta = carpeta.join(r);
        reusos.push(Reuso {
            ruta: r.clone(),
            tam: fs::metadata(&ruta)?.len(),
            sha256: sha256_de(&ruta)?,
        });
    }
    copiar_sin_paquete(stub, salida)?;
    let mut f = fs::OpenOptions::new().append(true).open(salida)?;
    let inicio = f.metadata()?.len();
    let (crc, total) = {
        let enc = DeflateEncoder::new(BufWriter::new(&mut f), Compression::best());
        let mut c = Contador {
            dentro: enc,
            crc: crc32fast::Hasher::new(),
            total: 0,
        };
        // Las de reutilizar primero: así se leen sin descomprimir lo demás (ver `reutilizables`).
        for r in &reusos {
            let largo = u16::try_from(r.ruta.len())
                .map_err(|_| io::Error::other(format!("path too long: {}", r.ruta)))?;
            if r.tam & REUSO != 0 {
                return Err(io::Error::other(format!("{} is too big", r.ruta)));
            }
            c.write_all(&largo.to_le_bytes())?;
            c.write_all(r.ruta.as_bytes())?;
            c.write_all(&(r.tam | REUSO).to_le_bytes())?;
            c.write_all(&r.sha256)?;
        }
        for rel in &archivos {
            let ruta = rel.as_bytes();
            let largo = u16::try_from(ruta.len())
                .map_err(|_| io::Error::other(format!("path too long: {rel}")))?;
            let mut entrada = File::open(carpeta.join(rel))?;
            let tam = entrada.metadata()?.len();
            c.write_all(&largo.to_le_bytes())?;
            c.write_all(ruta)?;
            c.write_all(&tam.to_le_bytes())?;
            let copiados = io::copy(&mut entrada, &mut c)?;
            if copiados != tam {
                return Err(io::Error::other(format!("{rel} changed while packing")));
            }
        }
        c.write_all(&0u16.to_le_bytes())?;
        let Contador { dentro, crc, total } = c;
        dentro.finish()?.flush()?;
        (crc.finalize(), total)
    };
    let largo = f.metadata()?.len() - inicio;
    let pie = Pie {
        inicio,
        largo,
        total,
        crc,
        archivos: u32::try_from(archivos.len() + reusos.len()).map_err(io::Error::other)?,
    };
    f.write_all(&pie.bytes())?;
    f.flush()?;
    Ok(pie)
}

/// Error de paquete dañado (corrupto o cortado): se ve igual pase lo que pase dentro.
fn danado(detalle: impl std::fmt::Display) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("the installer is damaged ({detalle}); download it again"),
    )
}

/// `read_exact` que da «dañado» si el paquete se acaba antes de tiempo.
fn leer_justo(r: &mut impl Read, buf: &mut [u8]) -> io::Result<()> {
    r.read_exact(buf).map_err(|e| {
        if e.kind() == io::ErrorKind::UnexpectedEof {
            danado("it ends early")
        } else {
            e
        }
    })
}

/// Lee y cuenta (CRC, total y avance).
struct Lector<R: Read, F: FnMut(u64)> {
    dentro: R,
    crc: crc32fast::Hasher,
    total: u64,
    avance: F,
}

impl<R: Read, F: FnMut(u64)> Read for Lector<R, F> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        // Lo que falle aquí es del paquete (deflate corrupto), no del disco de destino.
        let n = self.dentro.read(buf).map_err(danado)?;
        self.crc.update(&buf[..n]);
        self.total += n as u64;
        (self.avance)(self.total);
        Ok(n)
    }
}

/// Extra (plus): los archivos que el paquete de `exe` reutiliza del instalado (vacío: el
/// instalador completo). Solo descomprime el principio del paquete.
pub fn reutilizables(exe: &Path) -> io::Result<Vec<Reuso>> {
    let pie =
        pie_de(exe)?.ok_or_else(|| io::Error::other("this installer has no package inside"))?;
    let mut f = File::open(exe)?;
    f.seek(SeekFrom::Start(pie.inicio))?;
    let mut r = DeflateDecoder::new(BufReader::new(f.take(pie.largo)));
    let mut reusos = Vec::new();
    loop {
        let mut b2 = [0u8; 2];
        leer_justo(&mut r, &mut b2)?;
        let largo = u16::from_le_bytes(b2) as usize;
        if largo == 0 {
            return Ok(reusos);
        }
        let mut ruta = vec![0u8; largo];
        leer_justo(&mut r, &mut ruta)?;
        let mut b8 = [0u8; 8];
        leer_justo(&mut r, &mut b8)?;
        let tam = u64::from_le_bytes(b8);
        if tam & REUSO == 0 {
            return Ok(reusos);
        }
        let ruta = String::from_utf8(ruta).map_err(|_| danado("bad path"))?;
        ruta_segura(&ruta).ok_or_else(|| danado(format!("unsafe path {ruta}")))?;
        let mut sha256 = [0u8; 32];
        leer_justo(&mut r, &mut sha256)?;
        reusos.push(Reuso { ruta, tam: tam & !REUSO, sha256 });
    }
}

/// Descomprime el paquete de `exe` en `destino` (que debe estar vacía o no existir).
/// `avance` recibe los bytes sin comprimir leídos hasta ahora (de `pie.total`).
/// Devuelve las rutas relativas escritas. Extra (plus): la instalación usa
/// [`extraer_con_reusos`]; este (sin actualizaciones livianas) queda para las pruebas.
#[cfg(test)]
pub fn extraer(
    exe: &Path,
    destino: &Path,
    avance: impl FnMut(u64),
) -> io::Result<(Pie, Vec<String>)> {
    let (pie, escritos, reusos) = extraer_con_reusos(exe, destino, avance)?;
    if !reusos.is_empty() {
        return Err(io::Error::other("this is a light update: it needs Axolot already installed"));
    }
    Ok((pie, escritos))
}

/// Extra (plus): como [`extraer`]; además devuelve las entradas «reutilizar» (no escribe nada
/// de ellas: quien instala comprueba que estén).
pub fn extraer_con_reusos(
    exe: &Path,
    destino: &Path,
    avance: impl FnMut(u64),
) -> io::Result<(Pie, Vec<String>, Vec<Reuso>)> {
    let pie =
        pie_de(exe)?.ok_or_else(|| io::Error::other("this installer has no package inside"))?;
    let mut f = File::open(exe)?;
    f.seek(SeekFrom::Start(pie.inicio))?;
    let mut r = Lector {
        dentro: DeflateDecoder::new(BufReader::new(f.take(pie.largo))),
        crc: crc32fast::Hasher::new(),
        total: 0,
        avance,
    };
    fs::create_dir_all(destino)?;
    let mut escritos = Vec::new();
    let mut reusos = Vec::new();
    loop {
        let mut b2 = [0u8; 2];
        leer_justo(&mut r, &mut b2)?;
        let largo = u16::from_le_bytes(b2) as usize;
        if largo == 0 {
            break;
        }
        let mut ruta = vec![0u8; largo];
        leer_justo(&mut r, &mut ruta)?;
        let ruta = String::from_utf8(ruta).map_err(|_| danado("bad path"))?;
        let rel = ruta_segura(&ruta).ok_or_else(|| danado(format!("unsafe path {ruta}")))?;
        let mut b8 = [0u8; 8];
        leer_justo(&mut r, &mut b8)?;
        let tam = u64::from_le_bytes(b8);
        if tam & REUSO != 0 {
            let mut sha256 = [0u8; 32];
            leer_justo(&mut r, &mut sha256)?;
            reusos.push(Reuso { ruta, tam: tam & !REUSO, sha256 });
            continue;
        }
        let final_ = destino.join(&rel);
        if let Some(padre) = final_.parent() {
            fs::create_dir_all(padre)?;
        }
        let mut salida = BufWriter::new(File::create(&final_)?);
        let copiados = io::copy(&mut (&mut r).take(tam), &mut salida)?;
        salida.flush()?;
        if copiados != tam {
            return Err(danado(format!("it ends early in {ruta}")));
        }
        escritos.push(ruta);
    }
    let crc = r.crc.clone().finalize();
    let n = (escritos.len() + reusos.len()) as u64;
    if crc != pie.crc || r.total != pie.total || n != u64::from(pie.archivos) {
        return Err(danado("checksum mismatch"));
    }
    Ok((pie, escritos, reusos))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporal(nombre: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("axolot-setup-{nombre}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn rutas_seguras() {
        assert_eq!(ruta_segura("axolot.exe"), Some(PathBuf::from("axolot.exe")));
        assert_eq!(
            ruta_segura("data/README.txt"),
            Some(PathBuf::from("data").join("README.txt"))
        );
        for mala in ["", "../x", "a/../../x", "/x", "C:/x", "C:x", "a\\b", "./"] {
            assert_eq!(ruta_segura(mala), None, "{mala}");
        }
    }

    #[test]
    fn empaqueta_y_extrae_igual() {
        let base = temporal("ida-vuelta");
        let origen = base.join("origen");
        fs::create_dir_all(origen.join("data")).unwrap();
        fs::create_dir_all(origen.join("licenses")).unwrap();
        fs::write(origen.join("axolot.exe"), vec![7u8; 300_000]).unwrap();
        fs::write(origen.join("data/README.txt"), "hola").unwrap();
        fs::write(origen.join("licenses/vacio"), b"").unwrap();
        let stub = base.join("stub.exe");
        fs::write(&stub, b"MZ stub").unwrap();

        let salida = base.join("setup.exe");
        let pie = empaquetar(&stub, &origen, &salida).unwrap();
        assert_eq!(pie.archivos, 3);
        assert_eq!(pie.inicio, 7);
        assert_eq!(pie_de(&salida).unwrap(), Some(pie));
        assert_eq!(pie_de(&stub).unwrap(), None);
        assert_eq!(largo_sin_paquete(&salida).unwrap(), 7);

        // Empaquetar desde un instalador que ya lleva paquete no lo duplica.
        let otra = base.join("setup2.exe");
        empaquetar(&salida, &origen, &otra).unwrap();
        assert_eq!(
            fs::metadata(&otra).unwrap().len(),
            fs::metadata(&salida).unwrap().len()
        );

        let destino = base.join("destino");
        let mut visto = 0;
        let (_, escritos) = extraer(&salida, &destino, |n| visto = n).unwrap();
        assert_eq!(visto, pie.total);
        assert_eq!(
            escritos,
            ["axolot.exe", "data/README.txt", "licenses/vacio"]
        );
        assert_eq!(
            fs::read(destino.join("axolot.exe")).unwrap(),
            vec![7u8; 300_000]
        );
        assert_eq!(
            fs::read_to_string(destino.join("data/README.txt")).unwrap(),
            "hola"
        );

        // El desinstalador es el instalador sin paquete.
        let sin = base.join("desinstalar.exe");
        copiar_sin_paquete(&salida, &sin).unwrap();
        assert_eq!(fs::read(&sin).unwrap(), b"MZ stub");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn el_liviano_lleva_las_huellas_y_no_los_bytes() {
        let base = temporal("liviano");
        let origen = base.join("origen");
        fs::create_dir_all(origen.join("data")).unwrap();
        fs::write(origen.join("axolot.exe"), vec![7u8; 1000]).unwrap();
        fs::write(origen.join("avcodec-61.dll"), vec![9u8; 300_000]).unwrap();
        fs::write(origen.join("SDL3.dll"), b"sdl").unwrap();
        fs::write(origen.join("data/README.txt"), "hola").unwrap();
        let stub = base.join("stub.exe");
        fs::write(&stub, b"MZ stub").unwrap();

        let completo = base.join("completo.exe");
        empaquetar(&stub, &origen, &completo).unwrap();
        assert!(reutilizables(&completo).unwrap().is_empty());

        let ligero = base.join("ligero.exe");
        let reusar = ["avcodec-61.dll".to_owned(), "SDL3.dll".to_owned()];
        let pie = empaquetar_con(&stub, &origen, &ligero, &reusar).unwrap();
        assert_eq!(pie.archivos, 4);
        // Mucho más chico: no lleva los 300 KB de la DLL.
        assert!(fs::metadata(&ligero).unwrap().len() < 1000);
        let r = reutilizables(&ligero).unwrap();
        let rutas: Vec<_> = r.iter().map(|x| x.ruta.as_str()).collect();
        assert_eq!(rutas, ["avcodec-61.dll", "SDL3.dll"]);
        assert_eq!(r[0].tam, 300_000);
        assert_eq!(r[0].sha256, sha256_de(&origen.join("avcodec-61.dll")).unwrap());

        let destino = base.join("destino");
        let (_, escritos, reusos) = extraer_con_reusos(&ligero, &destino, |_| {}).unwrap();
        assert_eq!(escritos, ["axolot.exe", "data/README.txt"]);
        assert_eq!(reusos, r);
        assert!(!destino.join("avcodec-61.dll").exists());
        // `extraer` (lo de siempre) no acepta un liviano.
        assert!(extraer(&ligero, &base.join("destino2"), |_| {}).is_err());
        // Una ruta que no está en la carpeta no se puede reutilizar.
        let x = base.join("x.exe");
        assert!(empaquetar_con(&stub, &origen, &x, &["no-esta.dll".into()]).is_err());
        let _ = fs::remove_dir_all(&base);
    }

    /// Cuánto tarda en descomprimirse un instalador de verdad y cuánto ocupa (comprimido)
    /// cada archivo:
    /// `AXOLOT_PAQUETE=axolot-setup-X.exe cargo test --release -p axolot-setup medir_paquete -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn medir_paquete() {
        let Some(exe) = std::env::var_os("AXOLOT_PAQUETE").map(PathBuf::from) else {
            return;
        };
        let pie = pie_de(&exe).unwrap().unwrap();
        // Solo descomprimir (sin escribir nada), con el CRC como al instalar.
        let t = std::time::Instant::now();
        let mut f = File::open(&exe).unwrap();
        f.seek(SeekFrom::Start(pie.inicio)).unwrap();
        let mut dec = DeflateDecoder::new(BufReader::new(f.take(pie.largo)));
        let mut crc = crc32fast::Hasher::new();
        let mut buf = vec![0u8; 1 << 20];
        let mut por_archivo = Vec::new();
        fn leer(dec: &mut impl Read, n: usize, buf: &mut [u8], crc: &mut crc32fast::Hasher) {
            let mut falta = n;
            while falta > 0 {
                let tope = falta.min(buf.len());
                let k = dec.read(&mut buf[..tope]).unwrap();
                assert!(k > 0);
                crc.update(&buf[..k]);
                falta -= k;
            }
        }
        loop {
            leer(&mut dec, 2, &mut buf, &mut crc);
            let largo = u16::from_le_bytes([buf[0], buf[1]]) as usize;
            if largo == 0 {
                break;
            }
            leer(&mut dec, largo, &mut buf, &mut crc);
            let ruta = String::from_utf8(buf[..largo].to_vec()).unwrap();
            leer(&mut dec, 8, &mut buf, &mut crc);
            let tam = u64::from_le_bytes(buf[..8].try_into().unwrap());
            let antes = dec.total_in();
            leer(&mut dec, tam as usize, &mut buf, &mut crc);
            por_archivo.push((ruta, tam, dec.total_in() - antes));
        }
        let solo = t.elapsed();
        assert_eq!(crc.finalize(), pie.crc);
        por_archivo.sort_by_key(|x| std::cmp::Reverse(x.2));
        for (ruta, tam, comp) in por_archivo.iter().take(25) {
            println!("{:>10} {:>10}  {ruta}", tam, comp);
        }
        println!(
            "package {} MB compressed, {} MB uncompressed, {} files; inflate+crc only: {:.2} s",
            pie.largo / 1_000_000,
            pie.total / 1_000_000,
            pie.archivos,
            solo.as_secs_f64()
        );
        // Descomprimir y escribir, como al instalar.
        let destino = std::env::temp_dir().join(format!("axolot-medir-{}", std::process::id()));
        let _ = fs::remove_dir_all(&destino);
        let t = std::time::Instant::now();
        extraer(&exe, &destino, |_| {}).unwrap();
        println!("extract to {}: {:.2} s", destino.display(), t.elapsed().as_secs_f64());
        let _ = fs::remove_dir_all(&destino);
    }

    #[test]
    fn detecta_paquete_danado() {
        let base = temporal("danado");
        let origen = base.join("origen");
        fs::create_dir_all(&origen).unwrap();
        fs::write(
            origen.join("a.bin"),
            (0..50_000u32).map(|i| (i % 251) as u8).collect::<Vec<_>>(),
        )
        .unwrap();
        let stub = base.join("stub.exe");
        fs::write(&stub, b"MZ").unwrap();
        let salida = base.join("setup.exe");
        let pie = empaquetar(&stub, &origen, &salida).unwrap();
        // Un byte cambiado en medio del paquete.
        let mut todo = fs::read(&salida).unwrap();
        let medio = (pie.inicio + pie.largo / 2) as usize;
        todo[medio] ^= 0x55;
        fs::write(&salida, &todo).unwrap();
        assert!(extraer(&salida, &base.join("destino"), |_| {}).is_err());
        // Cortado: sin pie válido.
        fs::write(&salida, &todo[..todo.len() - 10]).unwrap();
        assert_eq!(pie_de(&salida).unwrap(), None);
        let _ = fs::remove_dir_all(&base);
    }
}
