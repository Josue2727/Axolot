//! Lector ZIP mínimo y estricto para los paquetes de extensiones (y un escritor igual de simple,
//! para las pruebas y para empaquetar).
//!
//! Solo lo que hace falta: entradas «stored» (0) y «deflate» (8), en un solo disco, sin cifrado y
//! sin ZIP64. Todo lo demás se rechaza. El directorio central manda, y cada cabecera local tiene
//! que coincidir con él (nombre, método y, sin descriptor de datos, CRC y tamaños). Las entradas
//! no se pueden pisar entre ellas, y al inflar nunca se lee más de lo declarado ni se acepta un
//! CRC distinto. Los campos extra (incluido el de nombre Unicode) se ignoran: el nombre es el del
//! directorio central y nada más.
//!
//! Los nombres se devuelven con `\` cambiada por `/` y sin comprobar: eso lo hace
//! [`crate::paquete`], que es quien decide qué se puede escribir en el disco.

use std::fmt;
use std::io::{Read, Write};

/// Sin comprimir.
pub const METODO_GUARDADO: u16 = 0;
/// Deflate.
pub const METODO_DEFLATE: u16 = 8;

const FIRMA_FIN: u32 = 0x0605_4b50;
const FIRMA_LOCALIZADOR_ZIP64: u32 = 0x0706_4b50;
const FIRMA_CENTRAL: u32 = 0x0201_4b50;
const FIRMA_LOCAL: u32 = 0x0403_4b50;
const LARGO_FIN: usize = 22;
const LARGO_CENTRAL: usize = 46;
const LARGO_LOCAL: usize = 30;

/// Bits de `flags`: cifrado, cifrado fuerte y directorio central enmascarado.
const FLAGS_CIFRADO: u16 = 0x0001 | 0x0040 | 0x2000;
/// Bit de `flags`: CRC y tamaños en un descriptor detrás de los datos.
const FLAG_DESCRIPTOR: u16 = 0x0008;
/// Bit de `flags`: el nombre va en UTF-8.
const FLAG_UTF8: u16 = 0x0800;
/// Atributo de Windows: punto de reanálisis (enlace simbólico o unión).
const ATRIBUTO_REPARSE: u32 = 0x0400;

/// Lo que este lector no admite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoSoportado {
    Cifrado,
    Zip64,
    VariosDiscos,
    Metodo(u16),
    /// Un enlace simbólico, una unión o un archivo especial.
    Enlace,
}

/// Por qué no se pudo leer el ZIP.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorZip {
    /// No es un ZIP (falta el final del directorio central) o está cortado.
    NoEsZip,
    NoSoportado(NoSoportado),
    /// Las cabeceras no cuadran, los datos se pisan o el CRC no coincide (el texto es para el
    /// registro, en inglés).
    Danado(&'static str),
    /// Más entradas que las permitidas.
    DemasiadasEntradas,
    /// La entrada pasa del tamaño máximo que se pidió al leerla.
    Grande,
}

impl fmt::Display for ErrorZip {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ErrorZip::NoEsZip => write!(f, "not a ZIP file (or truncated)"),
            ErrorZip::NoSoportado(NoSoportado::Cifrado) => write!(f, "encrypted entries"),
            ErrorZip::NoSoportado(NoSoportado::Zip64) => write!(f, "ZIP64 is not supported"),
            ErrorZip::NoSoportado(NoSoportado::VariosDiscos) => write!(f, "multi-disk archive"),
            ErrorZip::NoSoportado(NoSoportado::Metodo(m)) => {
                write!(f, "compression method {m} (only stored and deflate)")
            }
            ErrorZip::NoSoportado(NoSoportado::Enlace) => {
                write!(f, "symbolic link, junction or special file")
            }
            ErrorZip::Danado(d) => write!(f, "damaged archive: {d}"),
            ErrorZip::DemasiadasEntradas => write!(f, "too many entries"),
            ErrorZip::Grande => write!(f, "entry larger than allowed"),
        }
    }
}

/// Una entrada del directorio central, ya comprobada contra su cabecera local.
#[derive(Debug, Clone)]
pub struct Entrada {
    /// El nombre, con `/` como separador (sin comprobar).
    pub nombre: String,
    /// Termina en `/` (una carpeta, sin datos).
    pub directorio: bool,
    pub metodo: u16,
    pub crc: u32,
    /// Tamaño comprimido.
    pub comprimido: u64,
    /// Tamaño sin comprimir, el declarado (al leer se comprueba).
    pub tamano: u64,
    /// Dónde empiezan sus datos en el archivo.
    datos: usize,
}

/// Un ZIP abierto en memoria.
pub struct Zip<'a> {
    bytes: &'a [u8],
    entradas: Vec<Entrada>,
}

fn u16_en(b: &[u8], i: usize) -> Option<u16> {
    let s = b.get(i..i.checked_add(2)?)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn u32_en(b: &[u8], i: usize) -> Option<u32> {
    let s = b.get(i..i.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// El registro de fin del directorio central: el más cercano al final cuyo comentario llega
/// justo hasta el último byte.
fn buscar_fin(b: &[u8]) -> Result<usize, ErrorZip> {
    let ultimo = b.len().checked_sub(LARGO_FIN).ok_or(ErrorZip::NoEsZip)?;
    let primero = ultimo.saturating_sub(0xFFFF);
    (primero..=ultimo)
        .rev()
        .find(|&i| {
            u32_en(b, i) == Some(FIRMA_FIN)
                && u16_en(b, i + 20).is_some_and(|c| i + LARGO_FIN + usize::from(c) == b.len())
        })
        .ok_or(ErrorZip::NoEsZip)
}

fn danado(que: &'static str) -> ErrorZip {
    ErrorZip::Danado(que)
}

impl<'a> Zip<'a> {
    /// Lee el directorio central de `bytes` y comprueba cada entrada contra su cabecera local.
    /// No infla nada.
    pub fn abrir(bytes: &'a [u8], max_entradas: usize) -> Result<Self, ErrorZip> {
        let fin = buscar_fin(bytes)?;
        let campo16 = |i: usize| u16_en(bytes, fin + i).ok_or(ErrorZip::NoEsZip);
        let campo32 = |i: usize| u32_en(bytes, fin + i).ok_or(ErrorZip::NoEsZip);
        let (disco, disco_central) = (campo16(4)?, campo16(6)?);
        let (en_disco, total) = (campo16(8)?, campo16(10)?);
        let (largo_central, inicio_central) = (campo32(12)?, campo32(16)?);
        if fin >= 20 && u32_en(bytes, fin - 20) == Some(FIRMA_LOCALIZADOR_ZIP64) {
            return Err(ErrorZip::NoSoportado(NoSoportado::Zip64));
        }
        if total == u16::MAX || largo_central == u32::MAX || inicio_central == u32::MAX {
            return Err(ErrorZip::NoSoportado(NoSoportado::Zip64));
        }
        if disco != 0 || disco_central != 0 || en_disco != total {
            return Err(ErrorZip::NoSoportado(NoSoportado::VariosDiscos));
        }
        if usize::from(total) > max_entradas {
            return Err(ErrorZip::DemasiadasEntradas);
        }
        let inicio_central = inicio_central as usize;
        if inicio_central.checked_add(largo_central as usize) != Some(fin) {
            return Err(danado("the central directory doesn't end at its end record"));
        }

        let mut entradas = Vec::with_capacity(usize::from(total));
        // (cabecera local, fin de los datos) de cada entrada, para ver que no se pisen.
        let mut tramos: Vec<(usize, usize)> = Vec::with_capacity(usize::from(total));
        let mut pos = inicio_central;
        for _ in 0..total {
            let c = bytes
                .get(pos..pos + LARGO_CENTRAL)
                .filter(|_| pos + LARGO_CENTRAL <= fin)
                .ok_or(danado("truncated central directory"))?;
            let n16 = |i: usize| u16_en(c, i).unwrap_or(0);
            let n32 = |i: usize| u32_en(c, i).unwrap_or(0);
            if n32(0) != FIRMA_CENTRAL {
                return Err(danado("bad central directory entry"));
            }
            let (hecho_por, flags, metodo) = (n16(4), n16(8), n16(10));
            let (crc, comprimido, tamano) = (n32(16), n32(20), n32(24));
            let (largo_nombre, largo_extra, largo_comentario) =
                (usize::from(n16(28)), usize::from(n16(30)), usize::from(n16(32)));
            let (disco_inicio, atributos, local) = (n16(34), n32(38), n32(42));
            if flags & FLAGS_CIFRADO != 0 {
                return Err(ErrorZip::NoSoportado(NoSoportado::Cifrado));
            }
            if comprimido == u32::MAX || tamano == u32::MAX || local == u32::MAX {
                return Err(ErrorZip::NoSoportado(NoSoportado::Zip64));
            }
            if disco_inicio != 0 {
                return Err(ErrorZip::NoSoportado(NoSoportado::VariosDiscos));
            }
            if metodo != METODO_GUARDADO && metodo != METODO_DEFLATE {
                return Err(ErrorZip::NoSoportado(NoSoportado::Metodo(metodo)));
            }
            if metodo == METODO_GUARDADO && comprimido != tamano {
                return Err(danado("stored entry with two different sizes"));
            }
            let inicio_nombre = pos + LARGO_CENTRAL;
            let siguiente = inicio_nombre + largo_nombre + largo_extra + largo_comentario;
            if siguiente > fin {
                return Err(danado("truncated central directory"));
            }
            let nombre_crudo = &bytes[inicio_nombre..inicio_nombre + largo_nombre];
            if nombre_crudo.is_empty() {
                return Err(danado("entry without a name"));
            }
            // Unix (3): el tipo va en los 16 bits altos. Solo archivos y carpetas.
            if hecho_por >> 8 == 3 {
                let tipo = (atributos >> 16) & 0o170000;
                if tipo != 0 && tipo != 0o100000 && tipo != 0o040000 {
                    return Err(ErrorZip::NoSoportado(NoSoportado::Enlace));
                }
            }
            if atributos & ATRIBUTO_REPARSE != 0 {
                return Err(ErrorZip::NoSoportado(NoSoportado::Enlace));
            }
            let nombre = if flags & FLAG_UTF8 != 0 {
                std::str::from_utf8(nombre_crudo)
                    .map_err(|_| danado("entry name is not UTF-8"))?
                    .to_owned()
            } else {
                // CP437: lo que no es ASCII queda como U+FFFD y la comprobación de nombres lo
                // rechaza.
                String::from_utf8_lossy(nombre_crudo).into_owned()
            }
            .replace('\\', "/");
            let directorio = nombre.ends_with('/');
            if directorio && (tamano != 0 || comprimido != 0) {
                return Err(danado("folder entry with data"));
            }

            // La cabecera local tiene que decir lo mismo.
            let l = local as usize;
            if l + LARGO_LOCAL > inicio_central {
                return Err(danado("local header outside the data area"));
            }
            let cab = &bytes[l..l + LARGO_LOCAL];
            let m16 = |i: usize| u16_en(cab, i).unwrap_or(0);
            let m32 = |i: usize| u32_en(cab, i).unwrap_or(0);
            if m32(0) != FIRMA_LOCAL {
                return Err(danado("bad local header"));
            }
            let flags_local = m16(6);
            if flags_local & FLAGS_CIFRADO != 0 {
                return Err(ErrorZip::NoSoportado(NoSoportado::Cifrado));
            }
            if m16(8) != metodo {
                return Err(danado("local header and central directory disagree on the method"));
            }
            let (nombre_local, extra_local) = (usize::from(m16(26)), usize::from(m16(28)));
            if nombre_local != largo_nombre
                || bytes.get(l + LARGO_LOCAL..l + LARGO_LOCAL + nombre_local) != Some(nombre_crudo)
            {
                return Err(danado("local header and central directory disagree on the name"));
            }
            if flags_local & FLAG_DESCRIPTOR == 0
                && (m32(14) != crc || m32(18) != comprimido || m32(22) != tamano)
            {
                return Err(danado("local header and central directory disagree on the sizes"));
            }
            let datos = l + LARGO_LOCAL + nombre_local + extra_local;
            let fin_datos = datos
                .checked_add(comprimido as usize)
                .filter(|&f| f <= inicio_central)
                .ok_or(danado("entry data runs into the central directory"))?;
            tramos.push((l, fin_datos));
            entradas.push(Entrada {
                nombre,
                directorio,
                metodo,
                crc,
                comprimido: u64::from(comprimido),
                tamano: u64::from(tamano),
                datos,
            });
            pos = siguiente;
        }
        if pos != fin {
            return Err(danado("central directory size doesn't match its entries"));
        }
        // Dos entradas no pueden compartir bytes (así se arman las bombas que se solapan).
        tramos.sort_unstable();
        if tramos.windows(2).any(|w| w[0].1 > w[1].0) {
            return Err(danado("entries overlap"));
        }
        Ok(Zip { bytes, entradas })
    }

    pub fn entradas(&self) -> &[Entrada] {
        &self.entradas
    }

    /// Los bytes de `e` sin comprimir. Nunca infla más de lo declarado; si sale otra cantidad o
    /// el CRC no coincide, está dañado. Antes de inflar se mira que `e.tamano <= maximo`.
    pub fn leer(&self, e: &Entrada, maximo: u64) -> Result<Vec<u8>, ErrorZip> {
        if e.tamano > maximo {
            return Err(ErrorZip::Grande);
        }
        let datos = self
            .bytes
            .get(e.datos..e.datos + e.comprimido as usize)
            .ok_or(danado("entry data out of range"))?;
        let mut salida = Vec::with_capacity(e.tamano as usize);
        if e.metodo == METODO_GUARDADO {
            salida.extend_from_slice(datos);
        } else {
            flate2::read::DeflateDecoder::new(datos)
                .take(e.tamano + 1)
                .read_to_end(&mut salida)
                .map_err(|_| danado("compressed data is damaged"))?;
        }
        if salida.len() as u64 != e.tamano {
            return Err(danado("the data is not the size it declares"));
        }
        if crc32fast::hash(&salida) != e.crc {
            return Err(danado("CRC mismatch"));
        }
        Ok(salida)
    }
}

/// Un escritor ZIP mínimo: para empaquetar una extensión y para que las pruebas armen paquetes
/// (también los malos, con [`Opciones`]).
pub mod escribir {
    use super::*;

    /// Cómo se escribe una entrada. Lo de entrada es lo normal; lo demás sirve para las pruebas.
    #[derive(Debug, Clone)]
    pub struct Opciones {
        pub deflate: bool,
        pub flags: u16,
        /// `hecho_por` (el sistema en el byte alto: 0 = MS-DOS, 3 = Unix).
        pub hecho_por: u16,
        /// Modo Unix (va en los 16 bits altos de los atributos externos).
        pub modo_unix: Option<u32>,
        /// Atributos de Windows (los 16 bits bajos).
        pub atributos_dos: u32,
        /// Otro tamaño sin comprimir en las cabeceras (para mentir).
        pub tamano_declarado: Option<u32>,
        /// Otro CRC en las cabeceras.
        pub crc_declarado: Option<u32>,
    }

    impl Default for Opciones {
        fn default() -> Self {
            Opciones {
                deflate: true,
                flags: FLAG_UTF8,
                hecho_por: 20,
                modo_unix: None,
                atributos_dos: 0,
                tamano_declarado: None,
                crc_declarado: None,
            }
        }
    }

    /// Arma un ZIP en memoria.
    #[derive(Default)]
    pub struct Escritor {
        datos: Vec<u8>,
        central: Vec<u8>,
        n: u16,
    }

    impl Escritor {
        pub fn new() -> Self {
            Self::default()
        }

        /// Un archivo (o una carpeta, si `nombre` termina en `/`), comprimido.
        pub fn agregar(&mut self, nombre: &str, contenido: &[u8]) {
            self.agregar_con(nombre.as_bytes(), contenido, &Opciones::default());
        }

        pub fn agregar_con(&mut self, nombre: &[u8], contenido: &[u8], op: &Opciones) {
            let carpeta = nombre.ends_with(b"/");
            let deflate = op.deflate && !carpeta;
            let comprimido = if deflate {
                let mut enc = flate2::write::DeflateEncoder::new(
                    Vec::new(),
                    flate2::Compression::default(),
                );
                // Escribir en un Vec no falla.
                let _ = enc.write_all(contenido);
                enc.finish().unwrap_or_default()
            } else {
                contenido.to_vec()
            };
            let metodo = if deflate { METODO_DEFLATE } else { METODO_GUARDADO };
            let crc = op.crc_declarado.unwrap_or_else(|| crc32fast::hash(contenido));
            let tamano = op.tamano_declarado.unwrap_or(contenido.len() as u32);
            let local = self.datos.len() as u32;
            let largo_nombre = nombre.len() as u16;
            let atributos = op.modo_unix.map_or(0, |m| m << 16) | op.atributos_dos;

            let d = &mut self.datos;
            d.extend(FIRMA_LOCAL.to_le_bytes());
            d.extend(20u16.to_le_bytes());
            d.extend(op.flags.to_le_bytes());
            d.extend(metodo.to_le_bytes());
            d.extend([0u8; 4]); // hora y fecha
            d.extend(crc.to_le_bytes());
            d.extend((comprimido.len() as u32).to_le_bytes());
            d.extend(tamano.to_le_bytes());
            d.extend(largo_nombre.to_le_bytes());
            d.extend(0u16.to_le_bytes());
            d.extend(nombre);
            d.extend(&comprimido);

            let c = &mut self.central;
            c.extend(FIRMA_CENTRAL.to_le_bytes());
            c.extend(op.hecho_por.to_le_bytes());
            c.extend(20u16.to_le_bytes());
            c.extend(op.flags.to_le_bytes());
            c.extend(metodo.to_le_bytes());
            c.extend([0u8; 4]);
            c.extend(crc.to_le_bytes());
            c.extend((comprimido.len() as u32).to_le_bytes());
            c.extend(tamano.to_le_bytes());
            c.extend(largo_nombre.to_le_bytes());
            c.extend([0u8; 8]); // extra, comentario, disco, atributos internos
            c.extend(atributos.to_le_bytes());
            c.extend(local.to_le_bytes());
            c.extend(nombre);
            self.n += 1;
        }

        /// Los bytes del ZIP.
        pub fn terminar(mut self) -> Vec<u8> {
            let inicio = self.datos.len() as u32;
            let largo = self.central.len() as u32;
            self.datos.extend(&self.central);
            let d = &mut self.datos;
            d.extend(FIRMA_FIN.to_le_bytes());
            d.extend([0u8; 4]);
            d.extend(self.n.to_le_bytes());
            d.extend(self.n.to_le_bytes());
            d.extend(largo.to_le_bytes());
            d.extend(inicio.to_le_bytes());
            d.extend(0u16.to_le_bytes());
            self.datos
        }
    }
}

#[cfg(test)]
mod tests {
    use super::escribir::{Escritor, Opciones};
    use super::*;

    fn simple() -> Vec<u8> {
        let mut z = Escritor::new();
        z.agregar("extension.toml", b"formato = 1\n");
        z.agregar("temas/", b"");
        z.agregar_con(
            b"temas\\a.toml",
            &b"x".repeat(5000),
            &Opciones { deflate: false, ..Default::default() },
        );
        z.terminar()
    }

    #[test]
    fn ida_y_vuelta() {
        let bytes = simple();
        let zip = Zip::abrir(&bytes, 10).unwrap();
        let nombres: Vec<_> = zip.entradas().iter().map(|e| e.nombre.as_str()).collect();
        // La barra invertida pasa a `/`.
        assert_eq!(nombres, ["extension.toml", "temas/", "temas/a.toml"]);
        assert!(zip.entradas()[1].directorio);
        assert_eq!(zip.leer(&zip.entradas()[0], 100).unwrap(), b"formato = 1\n");
        assert_eq!(zip.leer(&zip.entradas()[2], 5000).unwrap().len(), 5000);
        // Más grande que lo que se pide: ni se infla.
        assert_eq!(zip.leer(&zip.entradas()[2], 4999), Err(ErrorZip::Grande));
        assert!(matches!(Zip::abrir(&bytes, 2), Err(ErrorZip::DemasiadasEntradas)));
    }

    #[test]
    fn rechaza_lo_que_no_es_zip_o_esta_cortado() {
        assert_eq!(Zip::abrir(b"", 10).err(), Some(ErrorZip::NoEsZip));
        assert_eq!(Zip::abrir(b"MZ\x90\0 esto es un exe", 10).err(), Some(ErrorZip::NoEsZip));
        let bytes = simple();
        for corte in [1, 10, 22, 40, bytes.len() / 2] {
            assert!(Zip::abrir(&bytes[..bytes.len() - corte], 10).is_err(), "corte {corte}");
        }
        // Basura delante (como un autoextraíble): los desplazamientos ya no cuadran.
        let mut delante = b"basura".to_vec();
        delante.extend(&bytes);
        assert!(Zip::abrir(&delante, 10).is_err());
    }

    #[test]
    fn rechaza_cifrado_metodos_raros_y_enlaces() {
        let uno = |nombre: &[u8], op: Opciones| {
            let mut z = Escritor::new();
            z.agregar_con(nombre, b"hola", &op);
            z.terminar()
        };
        let cifrado = uno(b"a.txt", Opciones { flags: 0x0801, ..Default::default() });
        assert_eq!(
            Zip::abrir(&cifrado, 10).err(),
            Some(ErrorZip::NoSoportado(NoSoportado::Cifrado))
        );
        // Un enlace simbólico de Unix (modo 0o120777) y una unión de Windows.
        let enlace = uno(
            b"a.txt",
            Opciones { hecho_por: 3 << 8, modo_unix: Some(0o120_777), ..Default::default() },
        );
        assert_eq!(
            Zip::abrir(&enlace, 10).err(),
            Some(ErrorZip::NoSoportado(NoSoportado::Enlace))
        );
        let union = uno(b"a.txt", Opciones { atributos_dos: 0x0410, ..Default::default() });
        assert_eq!(
            Zip::abrir(&union, 10).err(),
            Some(ErrorZip::NoSoportado(NoSoportado::Enlace))
        );
        // Un archivo normal de Unix sí.
        let normal = uno(
            b"a.txt",
            Opciones { hecho_por: 3 << 8, modo_unix: Some(0o100_644), ..Default::default() },
        );
        assert!(Zip::abrir(&normal, 10).is_ok());
        // Método 12 (bzip2).
        let mut bz = uno(b"a.txt", Opciones { deflate: false, ..Default::default() });
        for firma in [FIRMA_LOCAL, FIRMA_CENTRAL] {
            let i = bz.windows(4).position(|w| w == firma.to_le_bytes()).unwrap();
            let campo = if firma == FIRMA_LOCAL { 8 } else { 10 };
            bz[i + campo] = 12;
        }
        assert_eq!(
            Zip::abrir(&bz, 10).err(),
            Some(ErrorZip::NoSoportado(NoSoportado::Metodo(12)))
        );
    }

    #[test]
    fn el_tamano_declarado_manda_al_inflar() {
        // Dice 10 bytes, pero inflado da 1 MiB: se corta en 11 y se rechaza (bomba que miente).
        let mut z = Escritor::new();
        z.agregar_con(
            b"bomba.txt",
            &vec![0u8; 1 << 20],
            &Opciones { tamano_declarado: Some(10), ..Default::default() },
        );
        let bytes = z.terminar();
        let zip = Zip::abrir(&bytes, 10).unwrap();
        assert_eq!(zip.entradas()[0].tamano, 10);
        assert!(matches!(zip.leer(&zip.entradas()[0], 1 << 30), Err(ErrorZip::Danado(_))));
        // Y un CRC que no coincide.
        let mut z = Escritor::new();
        z.agregar_con(b"a.txt", b"hola", &Opciones { crc_declarado: Some(1), ..Default::default() });
        let bytes = z.terminar();
        let zip = Zip::abrir(&bytes, 10).unwrap();
        assert_eq!(zip.leer(&zip.entradas()[0], 100), Err(ErrorZip::Danado("CRC mismatch")));
    }

    #[test]
    fn rechaza_cabeceras_que_no_cuadran_y_entradas_que_se_pisan() {
        let bytes = simple();
        // Otro nombre en la cabecera local que en el directorio central («zip cloaking»).
        let mut otro = bytes.clone();
        let i = otro.windows(14).position(|w| w == b"extension.toml").unwrap();
        otro[i] = b'X';
        assert!(matches!(Zip::abrir(&otro, 10), Err(ErrorZip::Danado(_))));

        // Dos entradas del directorio central que apuntan a la misma cabecera local.
        let mut z = Escritor::new();
        z.agregar("a.txt", b"hola");
        z.agregar("a.txt", b"hola");
        let mut doble = z.terminar();
        let centrales: Vec<usize> = doble
            .windows(4)
            .enumerate()
            .filter(|(_, w)| *w == FIRMA_CENTRAL.to_le_bytes())
            .map(|(i, _)| i)
            .collect();
        // El desplazamiento de la segunda pasa a ser 0, el de la primera.
        doble[centrales[1] + 42..centrales[1] + 46].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(Zip::abrir(&doble, 10).err(), Some(ErrorZip::Danado("entries overlap")));
    }

    /// Bytes cambiados al azar (con semilla fija) nunca hacen entrar en pánico al lector.
    #[test]
    fn bytes_al_azar_no_lo_rompen() {
        let base = simple();
        let mut estado = 0x2545_F491_4F6C_DD1Du64;
        let mut azar = || {
            estado ^= estado << 13;
            estado ^= estado >> 7;
            estado ^= estado << 17;
            estado
        };
        for _ in 0..3000 {
            let mut b = base.clone();
            for _ in 0..(azar() % 6 + 1) {
                let i = (azar() as usize) % b.len();
                b[i] = azar() as u8;
            }
            if let Ok(zip) = Zip::abrir(&b, 10) {
                for e in zip.entradas() {
                    let _ = zip.leer(e, 1 << 16);
                }
            }
        }
    }
}
