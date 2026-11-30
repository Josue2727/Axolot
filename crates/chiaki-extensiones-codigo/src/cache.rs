//! La caché del código compilado (`<extensiones>/.cache/<id>.<hash>.cwasm`), para que abrir la
//! app no tenga que volver a compilar cada extensión.
//!
//! Cargar código ya compilado de wasmtime (`Component::deserialize`) es `unsafe`: con bytes
//! hechos a mano se puede ejecutar cualquier cosa. Por eso:
//!
//! - Un paquete nunca trae código compilado (solo `extension.wasm`, ver
//!   `chiaki_extensiones::paquete`).
//! - La app solo carga lo que compiló ella misma en este equipo: cada archivo lleva un HMAC-SHA256
//!   con una clave al azar que se crea la primera vez (`.cache/clave`), sobre la huella de la
//!   configuración de wasmtime (su versión, la CPU, las opciones), la versión de la app, el id,
//!   el SHA-256 del `.wasm` y el código compilado. Si algo no cuadra se borra y se compila otra
//!   vez.
//! - wasmtime, además, comprueba su propia cabecera, su versión y la configuración.
//!
//! Esto protege de un `.cwasm` copiado de otro equipo, de otra versión o de un paquete, y de un
//! archivo dañado. No protege de un programa que ya corre como el usuario y puede leer la clave:
//! ese ya puede hacer cualquier cosa con sus permisos.

use std::fs;
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};

use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use wasmtime::component::Component;
use wasmtime::Engine;

type HmacSha256 = Hmac<Sha256>;

/// Cómo empieza un archivo de la caché (sin la marca de la app).
const MAGIA: [u8; 8] = *b"EXTCWSM\x01";
/// El largo de la etiqueta (HMAC-SHA256).
const ETIQUETA: usize = 32;
/// Lo más grande que se lee de la caché.
const MAX_CACHE: u64 = 256 * 1024 * 1024;
/// El archivo de la clave.
const CLAVE: &str = "clave";

/// Un `Hasher` que va dando todo a SHA-256 (para la huella de la configuración de wasmtime).
struct HasherSha(Sha256);

impl Hasher for HasherSha {
    fn finish(&self) -> u64 {
        0
    }

    fn write(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }
}

/// La huella de todo lo que tiene que ser igual para poder usar código compilado antes.
pub fn huella(engine: &Engine) -> [u8; 32] {
    let mut h = HasherSha(Sha256::new());
    engine.precompile_compatibility_hash().hash(&mut h);
    h.0.update(b"\0app\0");
    h.0.update(env!("CARGO_PKG_VERSION").as_bytes());
    h.0.finalize().into()
}

/// La clave de la caché: la de `.cache/clave`, o una nueva. Si no se puede guardar, una solo para
/// esta vez (la caché no se usará al volver a abrir). `None` si el sistema no da azar: entonces no
/// se usa la caché.
pub fn clave(dir: &Path) -> Option<[u8; 32]> {
    let ruta = dir.join(CLAVE);
    if let Ok(m) = fs::symlink_metadata(&ruta) {
        if m.is_file() && m.len() == 32 {
            if let Ok(b) = fs::read(&ruta) {
                if let Ok(c) = <[u8; 32]>::try_from(b.as_slice()) {
                    return Some(c);
                }
            }
        }
    }
    let mut c = [0u8; 32];
    if let Err(e) = getrandom::getrandom(&mut c) {
        // Con una clave que se pueda adivinar, la caché no protegería de nada.
        tracing::warn!("extensions: no system randomness for the code cache key: {e}");
        return None;
    }
    let escrita = (|| {
        fs::create_dir_all(dir)?;
        let tmp = dir.join(format!("{CLAVE}.tmp-{}", std::process::id()));
        {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(&c)?;
            f.sync_all()?;
        }
        fs::rename(&tmp, &ruta)
    })();
    if let Err(e) = escrita {
        tracing::warn!("extensions: could not save the code cache key: {e}");
    }
    Some(c)
}

fn etiqueta(clave: &[u8; 32], huella: &[u8; 32], id: &str, sha_wasm: &[u8; 32], cwasm: &[u8]) -> HmacSha256 {
    let mut m = HmacSha256::new_from_slice(clave).expect("HMAC takes any key length");
    m.update(huella);
    m.update(sha_wasm);
    m.update(&(id.len() as u32).to_le_bytes());
    m.update(id.as_bytes());
    m.update(cwasm);
    m
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Dónde va el código compilado de `id` con este `.wasm`.
pub fn ruta(dir: &Path, id: &str, sha_wasm: &[u8; 32]) -> PathBuf {
    dir.join(format!("{id}.{}.cwasm", hex(&sha_wasm[..12])))
}

/// Cómo se consiguió el componente.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origen {
    Cache,
    Compilado,
}

/// El componente de `wasm` (ya revisado con `chiaki_extensiones::codigo::revisar`): de la caché de
/// `dir` si está y es de esta app en este equipo, o compilado (y guardado en la caché). Sin
/// `clave`, siempre compilado.
pub fn componente(
    engine: &Engine,
    dir: &Path,
    clave: Option<&[u8; 32]>,
    id: &str,
    wasm: &[u8],
) -> wasmtime::Result<(Component, Origen)> {
    let Some(clave) = clave else {
        return Ok((Component::new(engine, wasm)?, Origen::Compilado));
    };
    let sha: [u8; 32] = Sha256::digest(wasm).into();
    let huella = huella(engine);
    let archivo = ruta(dir, id, &sha);
    if let Some(c) = de_cache(engine, &archivo, clave, &huella, id, &sha) {
        return Ok((c, Origen::Cache));
    }
    let c = Component::new(engine, wasm)?;
    match c.serialize() {
        Ok(cwasm) => guardar(dir, &archivo, clave, &huella, id, &sha, &cwasm),
        Err(e) => tracing::warn!("extensions: {id}: could not serialize compiled code: {e}"),
    }
    Ok((c, Origen::Compilado))
}

fn de_cache(
    engine: &Engine,
    archivo: &Path,
    clave: &[u8; 32],
    huella: &[u8; 32],
    id: &str,
    sha: &[u8; 32],
) -> Option<Component> {
    let meta = fs::symlink_metadata(archivo).ok()?;
    let borrar = |por: &str| {
        tracing::info!("extensions: {id}: discarding cached code ({por})");
        let _ = fs::remove_file(archivo);
        None
    };
    if !meta.is_file() || meta.len() > MAX_CACHE {
        return borrar("not a file or too large");
    }
    let bytes = fs::read(archivo).ok()?;
    if bytes.len() < MAGIA.len() + ETIQUETA || bytes[..MAGIA.len()] != MAGIA {
        return borrar("unknown format");
    }
    let (tag, cwasm) = bytes[MAGIA.len()..].split_at(ETIQUETA);
    if etiqueta(clave, huella, id, sha, cwasm).verify_slice(tag).is_err() {
        return borrar("not made by this app on this computer");
    }
    // SAFETY: estos bytes los escribió `guardar` con el resultado de `Component::serialize` del
    // mismo motor: el HMAC (con la clave de este equipo, la huella de la configuración de
    // wasmtime, el id, el `.wasm` y el código) no cuadraría con otros. wasmtime vuelve a
    // comprobar su cabecera, su versión y su configuración antes de usarlos.
    match unsafe { Component::deserialize(engine, cwasm) } {
        Ok(c) => Some(c),
        Err(e) => {
            tracing::warn!("extensions: {id}: cached code not usable: {e}");
            borrar("rejected by the runtime")
        }
    }
}

fn guardar(dir: &Path, archivo: &Path, clave: &[u8; 32], huella: &[u8; 32], id: &str, sha: &[u8; 32], cwasm: &[u8]) {
    let tag = etiqueta(clave, huella, id, sha, cwasm).finalize().into_bytes();
    let r = (|| {
        fs::create_dir_all(dir)?;
        // El código de otras versiones de esta extensión ya no sirve.
        if let Some(base) = dir.parent() {
            chiaki_extensiones::instalar::borrar_cache_en(base, id);
        }
        let tmp = archivo.with_extension(format!("tmp-{}", std::process::id()));
        {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(&MAGIA)?;
            f.write_all(&tag)?;
            f.write_all(cwasm)?;
            f.sync_all()?;
        }
        fs::rename(&tmp, archivo)
    })();
    if let Err(e) = r {
        tracing::warn!("extensions: {id}: could not cache compiled code: {e}");
    }
}
