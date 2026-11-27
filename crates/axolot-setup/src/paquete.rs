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

use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;

pub const MAGIA: &[u8; 8] = b"AXOLOTPK";
pub const PIE: u64 = 40;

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
    let archivos = listar(carpeta)?;
    if archivos.is_empty() {
        return Err(io::Error::other(format!("{} is empty", carpeta.display())));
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
        archivos: u32::try_from(archivos.len()).map_err(io::Error::other)?,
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

/// Descomprime el paquete de `exe` en `destino` (que debe estar vacía o no existir).
/// `avance` recibe los bytes sin comprimir leídos hasta ahora (de `pie.total`).
/// Devuelve las rutas relativas escritas.
pub fn extraer(
    exe: &Path,
    destino: &Path,
    avance: impl FnMut(u64),
) -> io::Result<(Pie, Vec<String>)> {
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
    if crc != pie.crc || r.total != pie.total || escritos.len() as u64 != u64::from(pie.archivos) {
        return Err(danado("checksum mismatch"));
    }
    Ok((pie, escritos))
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
