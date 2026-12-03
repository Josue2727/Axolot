// SPDX-License-Identifier: AGPL-3.0-only
//! Secrets of the settings files on Linux: encrypted with a master key that lives in the
//! desktop keyring (Secret Service: GNOME Keyring, KWallet; the Secret portal inside Flatpak).
//!
//! The keyring holds one item, a random 32-byte key. Each secret value in the INI becomes
//! `axolot-llavero:<base64(nonce + ciphertext)>` (XChaCha20-Poly1305), so the file keeps its
//! shape and the keyring is asked once per run, not once per value. The name of the setting is
//! authenticated with the value: a value pasted under another setting does not open.
//!
//! What matters most is never losing a secret because the keyring was not there for a moment:
//!
//! - A value that cannot be opened now (keyring locked, unlock cancelled, no Secret Service,
//!   another key) is **kept aside exactly as it is** and written back unchanged on the next
//!   save, unless the user set a new value for it in the meantime (see [`reponer`]).
//! - Without a usable keyring, new secrets stay in clear text (the file is mode 0600) with one
//!   warning in the log; they are encrypted on the first save with a keyring.
//! - The keyring is asked at most once per process. If that fails, it is not asked again: no
//!   unlock prompt in a loop.
//!
//! The keyring is only used after [`usar_el_del_sistema`] (the app calls it when it starts).
//! Until then, and in every test, there is none: nothing here touches a real keyring by itself.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::XChaCha20Poly1305;

use crate::ini::IniStore;

/// Marks a value encrypted with the keyring's key (`<mark><base64>`).
pub const MARCA: &str = "axolot-llavero:";

const LARGO_CLAVE: usize = 32;
const LARGO_NONCE: usize = 24;
const PREFIJO_CONSOLAS: &str = "registered_hosts/";

/// Where the master key is kept.
pub trait Llavero: Send {
    /// The key. `Ok(None)`: the keyring works but has no key yet. `Err`: the keyring cannot be
    /// used now (locked and not unlocked, no Secret Service...); the text is for the log.
    fn leer(&mut self) -> Result<Option<Vec<u8>>, String>;
    /// Stores a new key.
    fn guardar(&mut self, clave: &[u8]) -> Result<(), String>;
}

enum Clave {
    /// The keyring was not asked yet.
    SinPedir,
    Lista([u8; LARGO_CLAVE]),
    /// It was asked and could not be used: not asked again in this process.
    NoHay,
}

/// A value that could not be opened when its file was read. It goes back to the file as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Retenido {
    /// The setting it was under.
    pub clave: String,
    /// The value as it was in the file, with its mark.
    pub crudo: String,
    /// For the secrets of a registered console: the console's `server_mac` as it was in the
    /// file. Consoles are numbered again on every save, so the value follows its console, not
    /// its number.
    pub consola: Option<String>,
}

/// The keyring, the key once it is known, and the values kept aside for each file.
pub struct Cofre {
    llavero: Option<Box<dyn Llavero>>,
    clave: Clave,
    retenidos: HashMap<PathBuf, Vec<Retenido>>,
    avisado_en_claro: bool,
}

impl Default for Cofre {
    fn default() -> Self {
        Cofre::new(None)
    }
}

impl Cofre {
    pub fn new(llavero: Option<Box<dyn Llavero>>) -> Self {
        Cofre {
            llavero,
            clave: Clave::SinPedir,
            retenidos: HashMap::new(),
            avisado_en_claro: false,
        }
    }

    /// The master key. `crear`: make one if the keyring has none (when there is something to
    /// encrypt; to open a value a new key would be of no use).
    fn clave(&mut self, crear: bool) -> Option<[u8; LARGO_CLAVE]> {
        match self.clave {
            Clave::Lista(c) => return Some(c),
            Clave::NoHay => return None,
            Clave::SinPedir => {}
        }
        let llavero = self.llavero.as_mut()?;
        let leida = match llavero.leer() {
            Ok(Some(c)) => match <[u8; LARGO_CLAVE]>::try_from(c.as_slice()) {
                Ok(c) => Some(c),
                Err(_) => {
                    tracing::warn!(
                        "settings: the key in the keyring has an unexpected size; secrets are left as they are"
                    );
                    self.clave = Clave::NoHay;
                    return None;
                }
            },
            Ok(None) if crear => match crear_clave(llavero.as_mut()) {
                Ok(c) => {
                    tracing::info!("settings: a new key for the saved secrets is in the keyring");
                    Some(c)
                }
                Err(e) => {
                    tracing::warn!("settings: could not store a key in the keyring: {e}");
                    self.clave = Clave::NoHay;
                    return None;
                }
            },
            // No key yet and nothing to encrypt: ask again when there is.
            Ok(None) => return None,
            Err(e) => {
                tracing::warn!(
                    "settings: the keyring cannot be used now ({e}); saved secrets stay as they are and it is not asked again until Axolot restarts"
                );
                self.clave = Clave::NoHay;
                return None;
            }
        };
        if let Some(c) = leida {
            self.clave = Clave::Lista(c);
        }
        leida
    }

    /// `claro` encrypted for the setting `clave`, with its mark. `None`: there is no key, so
    /// the value stays in clear text (warned once).
    pub fn cifrar(&mut self, clave: &str, claro: &str) -> Option<String> {
        let Some(k) = self.clave(true) else {
            if !self.avisado_en_claro {
                self.avisado_en_claro = true;
                tracing::warn!(
                    "settings: no keyring to encrypt the saved secrets with; they stay in plain text in a file only you can read, and are encrypted when a keyring is there"
                );
            }
            return None;
        };
        let mut nonce = [0u8; LARGO_NONCE];
        rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut nonce);
        let cifrado = XChaCha20Poly1305::new(&k.into())
            .encrypt(
                &nonce.into(),
                Payload {
                    msg: claro.as_bytes(),
                    aad: datos_asociados(clave).as_bytes(),
                },
            )
            .ok()?;
        let mut todo = nonce.to_vec();
        todo.extend_from_slice(&cifrado);
        Some(format!("{MARCA}{}", STANDARD.encode(todo)))
    }

    /// Opens a marked value (`cuerpo`: what follows the mark). `None`: it cannot be opened now.
    pub fn descifrar(&mut self, clave: &str, cuerpo: &str) -> Option<String> {
        let k = self.clave(false)?;
        let todo = STANDARD.decode(cuerpo.trim()).ok()?;
        if todo.len() <= LARGO_NONCE {
            return None;
        }
        let (nonce, cifrado) = todo.split_at(LARGO_NONCE);
        let nonce = <[u8; LARGO_NONCE]>::try_from(nonce).ok()?;
        let claro = XChaCha20Poly1305::new(&k.into())
            .decrypt(
                &nonce.into(),
                Payload {
                    msg: cifrado,
                    aad: datos_asociados(clave).as_bytes(),
                },
            )
            .ok()?;
        String::from_utf8(claro).ok()
    }

    /// The values kept aside for a file (from its last read or write).
    pub fn retenidos(&self, ruta: &Path) -> &[Retenido] {
        self.retenidos.get(ruta).map_or(&[], Vec::as_slice)
    }

    pub fn recordar(&mut self, ruta: &Path, retenidos: Vec<Retenido>) {
        if retenidos.is_empty() {
            self.retenidos.remove(ruta);
        } else {
            self.retenidos.insert(ruta.to_path_buf(), retenidos);
        }
    }
}

/// A new random key, stored in the keyring. Two Axolot processes can start at once (the app and
/// the capture viewer): a file lock makes sure only one of them creates the key and the other
/// reads it.
fn crear_clave(llavero: &mut dyn Llavero) -> Result<[u8; LARGO_CLAVE], String> {
    // The tests stay out of the session's runtime folder.
    let carpeta = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && !cfg!(test))
        .unwrap_or_else(std::env::temp_dir);
    let cerrojo = std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(carpeta.join("axolot-llavero.lock"))
        .ok();
    if let Some(c) = &cerrojo {
        // Without the lock the worst case is the race it prevents; go on anyway.
        let _ = c.lock();
    }
    // Somebody else may have created it while this process waited for the lock.
    if let Some(c) = llavero.leer()? {
        return <[u8; LARGO_CLAVE]>::try_from(c.as_slice())
            .map_err(|_| "the key in the keyring has an unexpected size".to_owned());
    }
    let mut clave = [0u8; LARGO_CLAVE];
    rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut clave);
    llavero.guardar(&clave)?;
    Ok(clave)
}

/// What is authenticated with each value: a version and the name of the setting. For the
/// secrets of a console the number is left out (`registered_hosts/*/rp_key`), because consoles
/// are numbered again on every save.
fn datos_asociados(clave: &str) -> String {
    let nombre = match campo_de_consola(clave) {
        Some((_, campo)) => format!("{PREFIJO_CONSOLAS}*/{campo}"),
        None => clave.to_owned(),
    };
    format!("Axolot/ajustes/1\0{nombre}")
}

/// `registered_hosts/3/rp_key` → (`3`, `rp_key`).
fn campo_de_consola(clave: &str) -> Option<(&str, &str)> {
    clave.strip_prefix(PREFIJO_CONSOLAS)?.split_once('/')
}

/// Does this setting have "nothing" in `store`? Missing, an empty string or a byte array of
/// zeros: the last two are what the app writes for a secret it does not have (no account, a
/// console that was loaded without its keys).
fn sin_valor(store: &IniStore, clave: &str) -> bool {
    match store.get_raw(clave) {
        None | Some("") => true,
        Some(_) => match store.byte_array(clave) {
            Some(bytes) => bytes.iter().all(|&b| b == 0),
            None => store.string_or(clave, "-").is_empty(),
        },
    }
}

/// Opens the marked values of a file that was just read. The ones that cannot be opened now are
/// taken out of `store` and returned: they must go back to the file as they are.
pub fn abrir(cofre: &mut Cofre, store: &mut IniStore) -> Vec<Retenido> {
    let mut retenidos = Vec::new();
    let mut v = Vec::with_capacity(store.entries().len());
    for (k, crudo) in store.entries() {
        let Some(cuerpo) = crudo.strip_prefix(MARCA) else {
            v.push((k.clone(), crudo.clone()));
            continue;
        };
        match cofre.descifrar(k, cuerpo) {
            Some(claro) => v.push((k.clone(), claro)),
            None => retenidos.push(Retenido {
                clave: k.clone(),
                crudo: crudo.clone(),
                consola: campo_de_consola(k).and_then(|(n, _)| {
                    store
                        .get_raw(&format!("{PREFIJO_CONSOLAS}{n}/server_mac"))
                        .map(str::to_owned)
                }),
            }),
        }
    }
    if !retenidos.is_empty() {
        tracing::warn!(
            "settings: {} saved secret(s) could not be opened now (keyring locked or missing); they are kept as they are",
            retenidos.len()
        );
    }
    *store = IniStore::from_entries(v);
    retenidos
}

/// Puts the values kept aside back into what is about to be written, and returns the ones
/// that went back (they are still kept aside for the next save).
///
/// A value goes back under its setting when that setting has nothing now (missing, empty or
/// zeros). If it has a real value, the user set a new one (signed in again, paired the console
/// again) and the new one wins. The secrets of a console go to whatever number that console has
/// now; if the console is gone, so are they.
pub fn reponer(store: &mut IniStore, retenidos: &[Retenido]) -> Vec<Retenido> {
    let mut siguen = Vec::new();
    for r in retenidos {
        let destino = match (&r.consola, campo_de_consola(&r.clave)) {
            (Some(mac), Some((_, campo))) => {
                let Some(n) = numero_de_consola(store, mac) else {
                    continue;
                };
                format!("{PREFIJO_CONSOLAS}{n}/{campo}")
            }
            // A console without `server_mac` in the file: only its own place is safe.
            _ => r.clave.clone(),
        };
        if sin_valor(store, &destino) {
            store.set_raw_value(&destino, r.crudo.clone());
            siguen.push(Retenido {
                clave: destino,
                crudo: r.crudo.clone(),
                consola: r.consola.clone(),
            });
        }
    }
    siguen
}

/// The number the console with this `server_mac` has in `store` now.
fn numero_de_consola(store: &IniStore, mac: &str) -> Option<String> {
    store.entries().iter().find_map(|(k, v)| {
        let (n, campo) = campo_de_consola(k)?;
        (campo == "server_mac" && v == mac).then(|| n.to_owned())
    })
}

/// The one for the whole process.
pub fn cofre() -> MutexGuard<'static, Cofre> {
    static COFRE: OnceLock<Mutex<Cofre>> = OnceLock::new();
    COFRE
        .get_or_init(|| Mutex::new(Cofre::default()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// From now on the desktop keyring is used (see the module). The app calls it once when it
/// starts. With `AXOLOT_SIN_LLAVERO` set it does nothing, and neither does it in tests or on
/// systems other than Linux: there the secrets stay as the file has them.
pub fn usar_el_del_sistema() {
    #[cfg(all(target_os = "linux", not(test)))]
    {
        if std::env::var_os("AXOLOT_SIN_LLAVERO").is_some_and(|v| !v.is_empty()) {
            tracing::info!("settings: AXOLOT_SIN_LLAVERO is set: the keyring is not used");
            return;
        }
        let mut c = cofre();
        if c.llavero.is_none() {
            c.llavero = Some(Box::new(sistema::SecretService));
            // A keyring that was "not there" before this call is asked for the first time now.
            c.clave = Clave::SinPedir;
        }
    }
}

/// The Secret Service through oo7, with the same features gpui and chiaki-xbox use (no second
/// copy is built): D-Bus on a desktop, the portal's encrypted file inside Flatpak.
#[cfg(target_os = "linux")]
#[cfg_attr(test, allow(dead_code))]
mod sistema {
    use std::time::Duration;

    use futures_lite::future::{block_on, or};

    use super::Llavero;

    const ETIQUETA: &str = "Axolot: key for the saved secrets";
    /// How long to wait for the keyring, unlock prompt included. After that the secrets stay as
    /// they are for this run.
    const ESPERA: Duration = Duration::from_secs(120);

    /// The tests use another type: they never touch the real key.
    const TIPO: &str = if cfg!(test) {
        "settings-key-test"
    } else {
        "settings-key"
    };

    fn atributos() -> Vec<(&'static str, &'static str)> {
        vec![("application", "axolot"), ("type", TIPO)]
    }

    /// For the log: only the text of the error.
    fn texto(e: oo7::Error) -> String {
        e.to_string()
    }

    /// The keyring, unlocked (if it is locked, the desktop asks for its password once).
    async fn abrir() -> Result<oo7::Keyring, String> {
        let llavero = oo7::Keyring::new().await.map_err(texto)?;
        llavero.unlock().await.map_err(texto)?;
        Ok(llavero)
    }

    /// Runs `f`, giving up after [`ESPERA`].
    fn esperar<T>(f: impl std::future::Future<Output = Result<T, String>>) -> Result<T, String> {
        block_on(or(f, async {
            async_io::Timer::after(ESPERA).await;
            Err("no answer from the keyring".to_owned())
        }))
    }

    pub struct SecretService;

    impl Llavero for SecretService {
        fn leer(&mut self) -> Result<Option<Vec<u8>>, String> {
            esperar(async {
                let llavero = abrir().await?;
                let items = llavero.search_items(&atributos()).await.map_err(texto)?;
                let Some(item) = items.into_iter().next() else {
                    return Ok(None);
                };
                item.unlock().await.map_err(texto)?;
                Ok(Some(
                    item.secret().await.map_err(texto)?.as_bytes().to_vec(),
                ))
            })
        }

        fn guardar(&mut self, clave: &[u8]) -> Result<(), String> {
            esperar(async {
                abrir()
                    .await?
                    .create_item(ETIQUETA, &atributos(), clave, true)
                    .await
                    .map_err(texto)
            })
        }
    }
}

/// The whole way with a real Secret Service. It creates one test item (its own type, never the
/// real key), reads it back and deletes it; the desktop may ask to unlock the keyring. Run it by
/// hand in a desktop session: `cargo test -p chiaki-settings -- --ignored de_verdad`.
#[cfg(all(test, target_os = "linux"))]
mod de_verdad {
    use futures_lite::future::block_on;

    use super::sistema::SecretService;
    use super::Llavero;

    #[test]
    #[ignore = "uses the desktop keyring of this session"]
    fn la_clave_va_y_vuelve_del_llavero_de_verdad() {
        let mut llavero = SecretService;
        let borrar = || {
            block_on(async {
                let l = oo7::Keyring::new().await.unwrap();
                l.unlock().await.unwrap();
                l.delete(&vec![
                    ("application", "axolot"),
                    ("type", "settings-key-test"),
                ])
                .await
                .unwrap();
            })
        };
        borrar();
        assert_eq!(llavero.leer().unwrap(), None);
        llavero.guardar(&[7; 32]).unwrap();
        assert_eq!(llavero.leer().unwrap(), Some(vec![7; 32]));
        // The real code path on top of it: a value goes and comes back.
        let mut cofre = super::Cofre::new(Some(Box::new(SecretService)));
        let cifrado = cofre
            .cifrar("settings/psn_refresh_token", "not-a-real-token")
            .unwrap();
        assert_eq!(
            cofre
                .descifrar("settings/psn_refresh_token", &cifrado[super::MARCA.len()..])
                .as_deref(),
            Some("not-a-real-token")
        );
        borrar();
        assert_eq!(llavero.leer().unwrap(), None);
    }
}

#[cfg(test)]
pub(crate) mod pruebas {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    use super::*;
    use crate::ini::Value;

    /// A keyring in memory that can be locked or missing, and counts how often it is asked.
    #[derive(Clone, Default)]
    pub struct Falso {
        pub clave: Arc<Mutex<Option<Vec<u8>>>>,
        /// `Some(text)`: every call fails with it (locked, cancelled, no service).
        pub falla: Arc<Mutex<Option<String>>>,
        pub pedidos: Arc<AtomicUsize>,
    }

    impl Falso {
        pub fn bloqueado() -> Self {
            let f = Falso::default();
            *f.falla.lock().unwrap() = Some("the keyring is locked".into());
            f
        }

        pub fn cofre(&self) -> Cofre {
            Cofre::new(Some(Box::new(self.clone())))
        }
    }

    impl Llavero for Falso {
        fn leer(&mut self) -> Result<Option<Vec<u8>>, String> {
            self.pedidos.fetch_add(1, Ordering::SeqCst);
            match &*self.falla.lock().unwrap() {
                Some(e) => Err(e.clone()),
                None => Ok(self.clave.lock().unwrap().clone()),
            }
        }

        fn guardar(&mut self, clave: &[u8]) -> Result<(), String> {
            if let Some(e) = &*self.falla.lock().unwrap() {
                return Err(e.clone());
            }
            *self.clave.lock().unwrap() = Some(clave.to_vec());
            Ok(())
        }
    }

    #[test]
    fn ida_y_vuelta() {
        let llavero = Falso::default();
        let mut c = llavero.cofre();
        let cifrado = c
            .cifrar("settings/psn_refresh_token", "token-de-prueba")
            .unwrap();
        assert!(cifrado.starts_with(MARCA));
        assert!(!cifrado.contains("token-de-prueba"));
        // The key was created in the keyring, 32 bytes.
        assert_eq!(llavero.clave.lock().unwrap().as_ref().unwrap().len(), 32);
        let cuerpo = &cifrado[MARCA.len()..];
        assert_eq!(
            c.descifrar("settings/psn_refresh_token", cuerpo).as_deref(),
            Some("token-de-prueba")
        );
        // The same text twice is not the same ciphertext.
        assert_ne!(
            c.cifrar("settings/psn_refresh_token", "token-de-prueba")
                .unwrap(),
            cifrado
        );
        // Another process with the same keyring opens it.
        assert_eq!(
            llavero
                .cofre()
                .descifrar("settings/psn_refresh_token", cuerpo)
                .as_deref(),
            Some("token-de-prueba")
        );
    }

    #[test]
    fn un_valor_bajo_otro_ajuste_no_se_abre() {
        let mut c = Falso::default().cofre();
        let cifrado = c.cifrar("settings/psn_refresh_token", "x").unwrap();
        let cuerpo = &cifrado[MARCA.len()..];
        assert_eq!(c.descifrar("settings/psn_auth_token", cuerpo), None);
        // The secrets of a console open under any number, but not under another field.
        let cifrado = c.cifrar("registered_hosts/1/rp_key", "k").unwrap();
        let cuerpo = &cifrado[MARCA.len()..];
        assert_eq!(
            c.descifrar("registered_hosts/2/rp_key", cuerpo).as_deref(),
            Some("k")
        );
        assert_eq!(c.descifrar("registered_hosts/1/ap_key", cuerpo), None);
    }

    #[test]
    fn basura_no_se_abre_ni_rompe() {
        let mut c = Falso::default().cofre();
        c.cifrar("a", "b").unwrap();
        assert_eq!(c.descifrar("a", "no es base64!"), None);
        assert_eq!(c.descifrar("a", ""), None);
        assert_eq!(c.descifrar("a", &STANDARD.encode([1u8; 10])), None);
        assert_eq!(c.descifrar("a", &STANDARD.encode([1u8; 80])), None);
    }

    #[test]
    fn otra_clave_no_abre() {
        let mut c = Falso::default().cofre();
        let cifrado = c.cifrar("a", "b").unwrap();
        // Another keyring (the old one was deleted): a different key.
        let mut otro = Falso::default().cofre();
        otro.cifrar("a", "c").unwrap();
        assert_eq!(otro.descifrar("a", &cifrado[MARCA.len()..]), None);
    }

    #[test]
    fn sin_llavero_no_se_cifra() {
        let mut c = Cofre::default();
        assert_eq!(c.cifrar("a", "b"), None);
        assert_eq!(c.descifrar("a", "AAAA"), None);
    }

    #[test]
    fn un_llavero_bloqueado_se_pide_una_sola_vez() {
        let llavero = Falso::bloqueado();
        let mut c = llavero.cofre();
        for _ in 0..5 {
            assert_eq!(c.cifrar("a", "b"), None);
            assert_eq!(c.descifrar("a", "AAAA"), None);
        }
        assert_eq!(llavero.pedidos.load(Ordering::SeqCst), 1);
        // Even if it is unlocked later, this process does not ask again.
        *llavero.falla.lock().unwrap() = None;
        assert_eq!(c.cifrar("a", "b"), None);
        assert_eq!(llavero.pedidos.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn para_abrir_no_se_crea_una_clave() {
        let llavero = Falso::default();
        let mut c = llavero.cofre();
        assert_eq!(c.descifrar("a", "AAAA"), None);
        assert!(llavero.clave.lock().unwrap().is_none());
        // And when there is something to encrypt, it is created then.
        assert!(c.cifrar("a", "b").is_some());
        assert!(llavero.clave.lock().unwrap().is_some());
    }

    #[test]
    fn dos_procesos_acaban_con_la_misma_clave() {
        let llavero = Falso::default();
        let (mut a, mut b) = (llavero.cofre(), llavero.cofre());
        let de_a = a.cifrar("x", "1").unwrap();
        let de_b = b.cifrar("x", "2").unwrap();
        assert_eq!(b.descifrar("x", &de_a[MARCA.len()..]).as_deref(), Some("1"));
        assert_eq!(a.descifrar("x", &de_b[MARCA.len()..]).as_deref(), Some("2"));
    }

    #[test]
    fn una_clave_de_otro_largo_no_se_usa() {
        let llavero = Falso::default();
        *llavero.clave.lock().unwrap() = Some(vec![1; 16]);
        let mut c = llavero.cofre();
        assert_eq!(c.cifrar("a", "b"), None);
        // And it was not replaced.
        assert_eq!(llavero.clave.lock().unwrap().as_ref().unwrap().len(), 16);
    }

    #[test]
    fn que_es_no_tener_valor() {
        let mut s = IniStore::new();
        s.set_value("vacio", Value::Str(String::new()));
        s.set_value("ceros", Value::ByteArray(vec![0; 16]));
        s.set_value("bytes", Value::ByteArray(vec![0, 1]));
        s.set_value("texto", Value::Str("abc".into()));
        s.set_value("cero", Value::Str("0".into()));
        assert!(sin_valor(&s, "no-esta"));
        assert!(sin_valor(&s, "vacio"));
        assert!(sin_valor(&s, "ceros"));
        assert!(!sin_valor(&s, "bytes"));
        assert!(!sin_valor(&s, "texto"));
        assert!(!sin_valor(&s, "cero"));
    }
}
