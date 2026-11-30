//! El almacén de cada extensión (capacidad `almacen`): claves y valores propios que quedan entre
//! sesiones y al actualizarla, en `<extensiones>/.datos/<id>/almacen.bin`.
//!
//! El formato es propio y pequeño, y se lee con cuidado (lo puede haber cambiado cualquiera):
//!
//! ```text
//! "ALM" 0x01 | cantidad: u32 | (largo de la clave: u8, clave, largo del valor: u32, valor)… | crc32: u32
//! ```
//!
//! Todo en little endian. Las claves van en orden y sin repetir, y el CRC cubre todo lo anterior.
//! Si algo no cuadra se empieza vacío (y el archivo dañado queda al lado, como `.danado`).

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use chiaki_extensiones::manifiesto::clave_valida;

/// Lo que puede ocupar en total (claves y valores).
pub const MAX_TOTAL: usize = 1024 * 1024;
/// Cuántas claves.
pub const MAX_CLAVES: usize = 256;
/// Lo que puede ocupar un valor.
pub const MAX_VALOR: usize = 64 * 1024;
/// El archivo, dentro de los datos de la extensión.
pub const ARCHIVO: &str = "almacen.bin";

const MAGIA: [u8; 4] = *b"ALM\x01";

/// Por qué no se guardó algo (lo mismo que `almacen.fallo` del WIT).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fallo {
    Lleno,
    ClaveInvalida,
    ValorGrande,
    NoSePudo,
}

/// Por qué un archivo del almacén no se pudo leer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorAlmacen {
    Corto,
    Magia,
    Crc,
    Clave,
    Desordenado,
    Grande,
    Sobra,
}

/// Lo que ocupa una clave con su valor.
fn peso(clave: &str, valor: &[u8]) -> usize {
    clave.len() + valor.len()
}

/// Pasa el almacén a bytes.
pub fn codificar(datos: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let mut v = Vec::with_capacity(12 + datos.iter().map(|(k, x)| 5 + peso(k, x)).sum::<usize>());
    v.extend_from_slice(&MAGIA);
    v.extend_from_slice(&(datos.len() as u32).to_le_bytes());
    for (k, x) in datos {
        v.push(k.len() as u8);
        v.extend_from_slice(k.as_bytes());
        v.extend_from_slice(&(x.len() as u32).to_le_bytes());
        v.extend_from_slice(x);
    }
    let crc = crc32fast::hash(&v);
    v.extend_from_slice(&crc.to_le_bytes());
    v
}

/// Lee bytes del almacén, con los mismos límites que al guardar.
pub fn decodificar(b: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, ErrorAlmacen> {
    if b.len() < 12 {
        return Err(ErrorAlmacen::Corto);
    }
    if b[..4] != MAGIA {
        return Err(ErrorAlmacen::Magia);
    }
    let (cuerpo, crc) = b.split_at(b.len() - 4);
    if crc32fast::hash(cuerpo).to_le_bytes() != crc {
        return Err(ErrorAlmacen::Crc);
    }
    let u32_en = |i: usize| -> Result<u32, ErrorAlmacen> {
        let s = cuerpo.get(i..i + 4).ok_or(ErrorAlmacen::Corto)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    };
    let cantidad = u32_en(4)? as usize;
    if cantidad > MAX_CLAVES {
        return Err(ErrorAlmacen::Grande);
    }
    let mut i = 8;
    let mut datos = BTreeMap::new();
    let mut total = 0usize;
    let mut anterior: Option<String> = None;
    for _ in 0..cantidad {
        let largo = *cuerpo.get(i).ok_or(ErrorAlmacen::Corto)? as usize;
        i += 1;
        let k = cuerpo.get(i..i + largo).ok_or(ErrorAlmacen::Corto)?;
        let k = std::str::from_utf8(k).map_err(|_| ErrorAlmacen::Clave)?;
        if !clave_valida(k) {
            return Err(ErrorAlmacen::Clave);
        }
        if anterior.as_deref().is_some_and(|a| a >= k) {
            return Err(ErrorAlmacen::Desordenado);
        }
        i += largo;
        let n = u32_en(i)? as usize;
        i += 4;
        if n > MAX_VALOR {
            return Err(ErrorAlmacen::Grande);
        }
        let x = cuerpo.get(i..i + n).ok_or(ErrorAlmacen::Corto)?;
        i += n;
        total += peso(k, x);
        if total > MAX_TOTAL {
            return Err(ErrorAlmacen::Grande);
        }
        anterior = Some(k.to_owned());
        datos.insert(k.to_owned(), x.to_vec());
    }
    if i != cuerpo.len() {
        return Err(ErrorAlmacen::Sobra);
    }
    Ok(datos)
}

/// El almacén de una extensión, en memoria. Los cambios se escriben con [`Almacen::escribir`]
/// (una vez por llamada a la extensión, no por cada `guardar`).
#[derive(Debug)]
pub struct Almacen {
    ruta: PathBuf,
    datos: BTreeMap<String, Vec<u8>>,
    usado: usize,
    sucio: bool,
    /// La última escritura falló: `guardar` lo dice hasta que una salga bien.
    fallo_al_escribir: bool,
}

impl Almacen {
    /// Lee el almacén de la carpeta de datos `dir` (vacío si no hay o está dañado).
    pub fn abrir(dir: &Path) -> Almacen {
        let ruta = dir.join(ARCHIVO);
        let datos = match fs::symlink_metadata(&ruta) {
            Ok(m) if m.is_file() && m.len() <= (MAX_TOTAL + MAX_CLAVES * 5 + 12) as u64 => {
                match fs::read(&ruta).map_err(|_| ErrorAlmacen::Corto).and_then(|b| decodificar(&b)) {
                    Ok(d) => d,
                    Err(e) => {
                        tracing::warn!("extensions: damaged store {} ({e:?}); starting empty", ruta.display());
                        let _ = fs::rename(&ruta, ruta.with_extension("danado"));
                        BTreeMap::new()
                    }
                }
            }
            Ok(_) => {
                tracing::warn!("extensions: store {} is not usable; starting empty", ruta.display());
                BTreeMap::new()
            }
            Err(_) => BTreeMap::new(),
        };
        let usado = datos.iter().map(|(k, v)| peso(k, v)).sum();
        Almacen { ruta, datos, usado, sucio: false, fallo_al_escribir: false }
    }

    pub fn guardar(&mut self, clave: &str, valor: Vec<u8>) -> Result<(), Fallo> {
        if !clave_valida(clave) {
            return Err(Fallo::ClaveInvalida);
        }
        if valor.len() > MAX_VALOR {
            return Err(Fallo::ValorGrande);
        }
        if self.fallo_al_escribir {
            return Err(Fallo::NoSePudo);
        }
        let antes = self.datos.get(clave).map_or(0, |v| peso(clave, v));
        let nuevo = self.usado - antes + peso(clave, &valor);
        let clave_nueva = !self.datos.contains_key(clave);
        if nuevo > MAX_TOTAL || (clave_nueva && self.datos.len() >= MAX_CLAVES) {
            return Err(Fallo::Lleno);
        }
        if self.datos.get(clave) != Some(&valor) {
            self.datos.insert(clave.to_owned(), valor);
            self.usado = nuevo;
            self.sucio = true;
        }
        Ok(())
    }

    pub fn leer(&self, clave: &str) -> Option<Vec<u8>> {
        self.datos.get(clave).cloned()
    }

    pub fn borrar(&mut self, clave: &str) {
        if let Some(v) = self.datos.remove(clave) {
            self.usado -= peso(clave, &v);
            self.sucio = true;
        }
    }

    pub fn claves(&self) -> Vec<String> {
        self.datos.keys().cloned().collect()
    }

    pub fn usado(&self) -> usize {
        self.usado
    }

    /// Escribe los cambios, si hay (en un temporal que se cambia por el anterior).
    pub fn escribir(&mut self) -> io::Result<()> {
        if !self.sucio {
            return Ok(());
        }
        let r = (|| {
            if let Some(dir) = self.ruta.parent() {
                fs::create_dir_all(dir)?;
            }
            let tmp = self.ruta.with_extension("tmp");
            {
                let mut f = fs::File::create(&tmp)?;
                f.write_all(&codificar(&self.datos))?;
                f.sync_all()?;
            }
            fs::rename(&tmp, &self.ruta)
        })();
        self.fallo_al_escribir = r.is_err();
        if r.is_ok() {
            self.sucio = false;
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn carpeta(nombre: &str) -> PathBuf {
        let c = std::env::temp_dir().join(format!(
            "axolot-almacen-{}-{nombre}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&c).unwrap();
        c
    }

    #[test]
    fn guarda_lee_y_queda() {
        let dir = carpeta("queda");
        let mut a = Almacen::abrir(&dir);
        assert!(a.claves().is_empty());
        a.guardar("clips", b"12".to_vec()).unwrap();
        a.guardar("tiempo.total", vec![0; 10]).unwrap();
        assert_eq!(a.leer("clips").as_deref(), Some(&b"12"[..]));
        a.escribir().unwrap();
        let mut b = Almacen::abrir(&dir);
        assert_eq!(b.claves(), ["clips", "tiempo.total"]);
        b.borrar("clips");
        b.escribir().unwrap();
        assert_eq!(Almacen::abrir(&dir).claves(), ["tiempo.total"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn limites() {
        let dir = carpeta("limites");
        let mut a = Almacen::abrir(&dir);
        assert_eq!(a.guardar("", vec![]), Err(Fallo::ClaveInvalida));
        assert_eq!(a.guardar("Mayus", vec![]), Err(Fallo::ClaveInvalida));
        assert_eq!(a.guardar("../x", vec![]), Err(Fallo::ClaveInvalida));
        assert_eq!(a.guardar(&"k".repeat(65), vec![]), Err(Fallo::ClaveInvalida));
        assert_eq!(a.guardar("k", vec![0; MAX_VALOR + 1]), Err(Fallo::ValorGrande));
        // 1 MiB en total.
        for i in 0..15 {
            a.guardar(&format!("k{i}"), vec![0; MAX_VALOR]).unwrap();
        }
        assert_eq!(a.guardar("otra", vec![0; MAX_VALOR]), Err(Fallo::Lleno));
        // Cambiar una existente por algo del mismo tamaño sí se puede.
        a.guardar("k0", vec![1; MAX_VALOR]).unwrap();
        // 256 claves.
        let mut b = Almacen::abrir(&carpeta("claves"));
        for i in 0..MAX_CLAVES {
            b.guardar(&format!("k{i}"), vec![]).unwrap();
        }
        assert_eq!(b.guardar("una-mas", vec![]), Err(Fallo::Lleno));
        b.guardar("k3", b"x".to_vec()).unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn un_archivo_danado_empieza_vacio() {
        let dir = carpeta("danado");
        let mut a = Almacen::abrir(&dir);
        a.guardar("k", b"v".to_vec()).unwrap();
        a.escribir().unwrap();
        let mut b = fs::read(dir.join(ARCHIVO)).unwrap();
        b[9] ^= 1;
        fs::write(dir.join(ARCHIVO), &b).unwrap();
        assert!(Almacen::abrir(&dir).claves().is_empty());
        assert!(dir.join("almacen.danado").is_file());
        fs::remove_dir_all(&dir).unwrap();
    }

    fn clave() -> impl Strategy<Value = String> {
        "[a-z0-9._-]{1,64}"
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(512))]

        /// Bytes al azar: nunca hace caer a la app.
        #[test]
        fn decodificar_bytes_al_azar(b in proptest::collection::vec(any::<u8>(), 0..4096)) {
            let _ = decodificar(&b);
        }

        /// Bytes al azar con la cabecera y el CRC bien puestos (llegan hasta el lector).
        #[test]
        fn decodificar_con_crc_valido(cuerpo in proptest::collection::vec(any::<u8>(), 0..4096), n in 0u32..300) {
            let mut b = MAGIA.to_vec();
            b.extend_from_slice(&n.to_le_bytes());
            b.extend_from_slice(&cuerpo);
            let crc = crc32fast::hash(&b);
            b.extend_from_slice(&crc.to_le_bytes());
            if let Ok(d) = decodificar(&b) {
                prop_assert!(d.len() <= MAX_CLAVES);
                prop_assert!(d.iter().map(|(k, v)| peso(k, v)).sum::<usize>() <= MAX_TOTAL);
            }
        }

        /// Lo que se guarda se lee igual.
        #[test]
        fn ida_y_vuelta(datos in proptest::collection::btree_map(clave(), proptest::collection::vec(any::<u8>(), 0..512), 0..40)) {
            prop_assert_eq!(decodificar(&codificar(&datos)).unwrap(), datos);
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        /// Las operaciones de la extensión, en cualquier orden y con cualquier dato: los límites
        /// se cumplen siempre y lo que queda en el disco es lo que hay en memoria.
        #[test]
        fn operaciones_al_azar(ops in proptest::collection::vec(
            (any::<bool>(), "[a-z0-9._A-Z/-]{0,70}", 0usize..(MAX_VALOR + 2), any::<u8>()), 0..80)
        ) {
            let dir = carpeta("azar");
            let mut a = Almacen::abrir(&dir);
            for (guardar, k, largo, byte) in ops {
                if guardar {
                    let r = a.guardar(&k, vec![byte; largo]);
                    if !clave_valida(&k) {
                        prop_assert_eq!(r, Err(Fallo::ClaveInvalida));
                    } else if largo > MAX_VALOR {
                        prop_assert_eq!(r, Err(Fallo::ValorGrande));
                    }
                } else {
                    a.borrar(&k);
                }
                prop_assert!(a.usado() <= MAX_TOTAL);
                prop_assert!(a.claves().len() <= MAX_CLAVES);
            }
            a.escribir().unwrap();
            let b = Almacen::abrir(&dir);
            prop_assert_eq!(b.claves(), a.claves());
            for k in a.claves() {
                prop_assert_eq!(b.leer(&k), a.leer(&k));
            }
            fs::remove_dir_all(&dir).unwrap();
        }
    }
}
