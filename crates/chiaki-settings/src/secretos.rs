// SPDX-License-Identifier: AGPL-3.0-only
// Extra: módulo nuevo de Axolot.
//! Los secretos de los archivos de ajustes, cifrados en el disco.
//!
//! El formato de `settings.ini` es el de QSettings (compatible con chiaki-ng), así que los
//! tokens de PSN y las claves de cada consola registrada quedaban en texto plano: cualquier
//! programa o copia de seguridad que leyera el archivo se llevaba la cuenta. Ahora, al escribir
//! un archivo de ajustes, el valor de cada clave secreta ([`es_secreta`]) se cifra; al leerlo,
//! se descifra, y en memoria todo sigue igual que antes.
//!
//! - **Windows:** DPAPI (`CryptProtectData`) del usuario, sin interfaz, con entropía propia que
//!   incluye el nombre de la clave: solo tu usuario de Windows en esta PC lo descifra, y un
//!   valor no sirve copiado en otra clave. Es lo mismo que ya usa la cuenta Xbox
//!   (`chiaki-xbox`).
//! - **Linux:** a key kept in the desktop keyring (Secret Service) encrypts each value; see
//!   [`crate::llavero`]. A value that cannot be opened because the keyring is locked or missing
//!   is not thrown away: it is kept as it is and written back on the next save. Without a
//!   keyring the secrets stay in clear text, in a file only its owner can read (mode 0600).
//! - **Other systems:** not encrypted; the file is mode 0600.
//!
//! Un archivo viejo con los secretos en claro se lee igual y queda cifrado al guardar. Un valor
//! cifrado que no se puede descifrar (el archivo vino de otra PC u otro usuario) se descarta y
//! se avisa en el log: hay que volver a iniciar sesión o vincular esa consola. Nunca se escribe
//! un secreto en claro porque falló el cifrado: entonces el guardado falla y los datos siguen en
//! memoria.

use std::path::Path;

use crate::ini::IniStore;

/// Marca de un valor cifrado con DPAPI (`<marca><base64>`).
pub const MARCA: &str = "axolot-dpapi:";

/// Claves exactas que son secretas.
const CLAVES: [&str; 3] = [
    "settings/psn_auth_token",
    "settings/psn_refresh_token",
    "settings/psn_account_id",
];

/// Campos secretos de cada consola registrada (`registered_hosts/<n>/<campo>`, también en los
/// archivos de perfil).
const CAMPOS_DE_CONSOLA: [&str; 4] = ["rp_regist_key", "rp_key", "ap_key", "console_pin"];

/// ¿El valor de `clave` es un secreto (token de la cuenta, clave o PIN de una consola)?
pub fn es_secreta(clave: &str) -> bool {
    if CLAVES.contains(&clave) {
        return true;
    }
    let Some(resto) = clave.strip_prefix("registered_hosts/") else {
        return false;
    };
    match resto.rsplit_once('/') {
        Some((_, campo)) => CAMPOS_DE_CONSOLA.contains(&campo),
        None => false,
    }
}

/// ¿El valor (en bruto, como está en el archivo) viene cifrado?
pub fn esta_cifrado(bruto: &str) -> bool {
    // Outside Windows also the values encrypted with the keyring's key.
    #[cfg(not(windows))]
    if bruto.starts_with(crate::llavero::MARCA) {
        return true;
    }
    bruto.starts_with(MARCA)
}

/// Lo que hay que escribir en el disco: una copia con los secretos cifrados. Los que ya vienen
/// cifrados (o vacíos) quedan igual.
pub fn sellar(store: &IniStore) -> std::io::Result<IniStore> {
    #[cfg(windows)]
    let r = sellar_con(store, &mut |k, bruto| {
        sistema::cifrar(k, bruto.as_bytes()).map_err(|e| e.to_string())
    });
    #[cfg(not(windows))]
    let r = sellar_con_cofre(&mut crate::llavero::cofre(), store);
    r
}

/// [`sellar`] with the key of `cofre`. Without a keyring the value stays as it is.
#[cfg(not(windows))]
fn sellar_con_cofre(
    cofre: &mut crate::llavero::Cofre,
    store: &IniStore,
) -> std::io::Result<IniStore> {
    sellar_con(store, &mut |k, bruto| {
        Ok(cofre.cifrar(k, bruto).unwrap_or_else(|| bruto.to_owned()))
    })
}

/// [`sellar`], with `cifrar(setting, raw value)` doing the encryption.
fn sellar_con(
    store: &IniStore,
    cifrar: &mut dyn FnMut(&str, &str) -> Result<String, String>,
) -> std::io::Result<IniStore> {
    let mut v = Vec::with_capacity(store.entries().len());
    for (k, bruto) in store.entries() {
        if es_secreta(k) && !bruto.is_empty() && !esta_cifrado(bruto) {
            let cifrado = cifrar(k, bruto).map_err(|e| {
                std::io::Error::other(format!("could not encrypt a secret setting: {e}"))
            })?;
            v.push((k.clone(), cifrado));
        } else {
            v.push((k.clone(), bruto.clone()));
        }
    }
    Ok(IniStore::from_entries(v))
}

/// Descifra en el lugar los secretos de un archivo recién leído. Los que no se pueden descifrar
/// se quitan (ver el módulo). Devuelve cuántos había en claro (para el log: se cifran al
/// guardar).
pub fn abrir(store: &mut IniStore) -> usize {
    // Linux: the values encrypted with the keyring's key first. The ones that cannot be opened
    // now leave `store`; [`leer`] is the one that keeps them for the next save of their file.
    #[cfg(not(windows))]
    let _ = crate::llavero::abrir(&mut crate::llavero::cofre(), store);
    abrir_dpapi(store)
}

/// [`abrir`] for the values marked with [`MARCA`] (DPAPI).
fn abrir_dpapi(store: &mut IniStore) -> usize {
    let mut en_claro = 0;
    let mut descartados = 0;
    let mut v = Vec::with_capacity(store.entries().len());
    for (k, bruto) in store.entries() {
        if !esta_cifrado(bruto) {
            if es_secreta(k) && !bruto.is_empty() {
                en_claro += 1;
            }
            v.push((k.clone(), bruto.clone()));
            continue;
        }
        match sistema::descifrar(k, &bruto[MARCA.len()..]) {
            Some(claro) => v.push((k.clone(), claro)),
            None => descartados += 1,
        }
    }
    if descartados > 0 {
        tracing::warn!(
            "settings: {descartados} saved secret(s) could not be decrypted (file from another PC or user?); sign in to PSN or pair those consoles again"
        );
    }
    *store = IniStore::from_entries(v);
    en_claro
}

/// Lee un archivo de ajustes y descifra sus secretos.
pub fn leer(ruta: &Path) -> std::io::Result<IniStore> {
    #[cfg(not(windows))]
    let r = leer_con_cofre(&mut crate::llavero::cofre(), ruta);
    #[cfg(windows)]
    let r = leer_con(ruta, &mut |_| {});
    r
}

/// [`leer`] with the key of `cofre`. What it cannot open now is kept in `cofre` for this file,
/// to write it back as it is.
#[cfg(not(windows))]
fn leer_con_cofre(cofre: &mut crate::llavero::Cofre, ruta: &Path) -> std::io::Result<IniStore> {
    leer_con(ruta, &mut |s| {
        let retenidos = crate::llavero::abrir(cofre, s);
        cofre.recordar(ruta, retenidos);
    })
}

/// [`leer`]; `antes` sees the file as it was read, before the DPAPI values are opened.
fn leer_con(ruta: &Path, antes: &mut dyn FnMut(&mut IniStore)) -> std::io::Result<IniStore> {
    let texto = std::fs::read_to_string(ruta)?;
    let mut s = IniStore::parse(&texto);
    antes(&mut s);
    let en_claro = abrir_dpapi(&mut s);
    if en_claro > 0 {
        tracing::info!(
            "settings: {en_claro} secret(s) stored in plain text in {}; they will be encrypted on the next save",
            ruta.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()
        );
    }
    Ok(s)
}

/// Escribe un archivo de ajustes con los secretos cifrados (a un temporal y luego lo
/// renombra, para no dejarlo a medias).
pub fn escribir(ruta: &Path, store: &IniStore) -> std::io::Result<()> {
    #[cfg(not(windows))]
    let r = escribir_con_cofre(&mut crate::llavero::cofre(), ruta, store);
    #[cfg(windows)]
    let r = escribir_sellado(ruta, sellar(store)?);
    r
}

/// [`escribir`] with the key of `cofre`. The values of this file that could not be opened when
/// it was read go back first, as they were (see [`crate::llavero::reponer`]).
#[cfg(not(windows))]
fn escribir_con_cofre(
    cofre: &mut crate::llavero::Cofre,
    ruta: &Path,
    store: &IniStore,
) -> std::io::Result<()> {
    let mut copia = store.clone();
    let siguen = crate::llavero::reponer(&mut copia, cofre.retenidos(ruta));
    let sellado = sellar_con_cofre(cofre, &copia)?;
    escribir_sellado(ruta, sellado)?;
    cofre.recordar(ruta, siguen);
    Ok(())
}

/// Writes a store that is already sealed.
fn escribir_sellado(ruta: &Path, sellado: IniStore) -> std::io::Result<()> {
    let texto = sellado.to_ini_string();
    let temporal = ruta.with_extension("ini.tmp");
    std::fs::write(&temporal, &texto)?;
    solo_dueno(&temporal);
    if std::fs::rename(&temporal, ruta).is_ok() {
        return Ok(());
    }
    // Si no se pudo reemplazar (otro programa lo tenía abierto sin dejar borrarlo), se escribe
    // directo, como antes: el texto ya va cifrado.
    let _ = std::fs::remove_file(&temporal);
    std::fs::write(ruta, texto)?;
    solo_dueno(ruta);
    Ok(())
}

/// Permisos 0600 donde los hay (Linux, macOS).
#[cfg(unix)]
fn solo_dueno(ruta: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(ruta, std::fs::Permissions::from_mode(0o600));
}

#[cfg(not(unix))]
fn solo_dueno(_ruta: &Path) {}

#[cfg(windows)]
// DPAPI es una API de C: el `unsafe` queda en este módulo, con cada llamada justificada.
#[allow(unsafe_code)]
mod sistema {
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine;
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    use super::MARCA;

    /// Entropía: versión + nombre de la clave (un valor no se descifra en otra clave).
    fn entropia(clave: &str) -> Vec<u8> {
        let mut e = b"Axolot/ajustes/1\0".to_vec();
        e.extend_from_slice(clave.as_bytes());
        e
    }

    fn blob(datos: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB {
            cbData: datos.len() as u32,
            pbData: datos.as_ptr() as *mut u8,
        }
    }

    /// Copia la salida de DPAPI y la libera con `LocalFree`.
    fn tomar(salida: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        // SAFETY: DPAPI devolvió `cbData` bytes válidos en `pbData`, reservados con LocalAlloc.
        let datos =
            unsafe { std::slice::from_raw_parts(salida.pbData, salida.cbData as usize) }.to_vec();
        // SAFETY: `pbData` viene de DPAPI y no se usa después.
        unsafe { LocalFree(Some(HLOCAL(salida.pbData.cast()))) };
        datos
    }

    /// `<marca><base64 del blob de DPAPI>`.
    pub fn cifrar(clave: &str, claro: &[u8]) -> windows::core::Result<String> {
        let e = entropia(clave);
        let (entrada, ent) = (blob(claro), blob(&e));
        let mut salida = CRYPT_INTEGER_BLOB::default();
        // SAFETY: blobs de entrada vivos durante la llamada; la salida la libera `tomar`.
        unsafe {
            CryptProtectData(
                &entrada,
                None,
                Some(&ent),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut salida,
            )?;
        }
        Ok(format!("{MARCA}{}", STANDARD.encode(tomar(salida))))
    }

    /// El valor en bruto original, o `None` si no es de este usuario y esta PC (o está roto).
    pub fn descifrar(clave: &str, b64: &str) -> Option<String> {
        let cifrado = STANDARD.decode(b64.trim()).ok()?;
        let e = entropia(clave);
        let (entrada, ent) = (blob(&cifrado), blob(&e));
        let mut salida = CRYPT_INTEGER_BLOB::default();
        // SAFETY: lo mismo que en `cifrar`.
        unsafe {
            CryptUnprotectData(
                &entrada,
                None,
                Some(&ent),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut salida,
            )
            .ok()?;
        }
        String::from_utf8(tomar(salida)).ok()
    }
}

#[cfg(not(windows))]
mod sistema {
    /// Un valor cifrado con DPAPI no se puede abrir fuera de Windows.
    pub fn descifrar(_clave: &str, _b64: &str) -> Option<String> {
        None
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::ini::Value;

    #[test]
    fn que_es_secreto() {
        assert!(es_secreta("settings/psn_refresh_token"));
        assert!(es_secreta("settings/psn_auth_token"));
        assert!(es_secreta("settings/psn_account_id"));
        assert!(es_secreta("registered_hosts/1/rp_key"));
        assert!(es_secreta("registered_hosts/12/rp_regist_key"));
        assert!(es_secreta("registered_hosts/3/console_pin"));
        assert!(es_secreta("registered_hosts/3/ap_key"));
        // No secretos.
        assert!(!es_secreta("settings/psn_auth_token_expiry"));
        assert!(!es_secreta("registered_hosts/1/server_nickname"));
        assert!(!es_secreta("registered_hosts/size"));
        assert!(!es_secreta("settings/rp_key"));
        assert!(!es_secreta("hidden_hosts/1/rp_key"));
    }

    fn ejemplo() -> IniStore {
        let mut s = IniStore::new();
        s.set_value("settings/audio_volume", Value::Int(80));
        s.set_value("settings/psn_refresh_token", Value::Str("token-de-prueba".into()));
        s.set_value("settings/psn_account_id", Value::Str("AAECAwQFBgc=".into()));
        s.set_value("registered_hosts/1/server_nickname", Value::Str("PS5".into()));
        s.set_value("registered_hosts/1/rp_key", Value::ByteArray(vec![7; 16]));
        s.set_value("registered_hosts/1/console_pin", Value::Str(String::new()));
        s
    }

    #[cfg(windows)]
    #[test]
    fn ida_y_vuelta_con_dpapi() {
        let claro = ejemplo();
        let sellado = sellar(&claro).unwrap();
        // Lo que no es secreto, igual; los secretos, cifrados y sin el texto original.
        let texto = sellado.to_ini_string();
        assert!(texto.contains("audio_volume=80"));
        assert!(texto.contains("server_nickname=PS5"));
        assert!(!texto.contains("token-de-prueba"));
        assert!(!texto.contains("AAECAwQFBgc="));
        assert!(esta_cifrado(sellado.get_raw("settings/psn_refresh_token").unwrap()));
        assert!(esta_cifrado(sellado.get_raw("registered_hosts/1/rp_key").unwrap()));
        // Un secreto vacío no se cifra (no hay nada que proteger).
        assert_eq!(sellado.get_raw("registered_hosts/1/console_pin"), Some(""));
        // Volver a sellar lo ya sellado no lo toca.
        assert_eq!(sellar(&sellado).unwrap(), sellado);
        // Leer el archivo devuelve exactamente lo de antes (mismos valores en bruto).
        let mut leido = IniStore::parse(&texto);
        assert_eq!(abrir(&mut leido), 0);
        assert_eq!(leido, claro);
        assert_eq!(
            leido.byte_array("registered_hosts/1/rp_key"),
            Some(vec![7; 16])
        );
    }

    #[cfg(windows)]
    #[test]
    fn un_valor_en_otra_clave_no_se_abre() {
        let sellado = sellar(&ejemplo()).unwrap();
        let token = sellado.get_raw("settings/psn_refresh_token").unwrap().to_owned();
        // El blob del token puesto en la clave de la consola: la entropía no coincide.
        let mut s = IniStore::new();
        s.set_raw_value("registered_hosts/1/rp_key", token);
        abrir(&mut s);
        assert!(!s.contains("registered_hosts/1/rp_key"));
    }

    #[test]
    fn archivo_viejo_en_claro_se_lee_igual() {
        let claro = ejemplo();
        let mut leido = IniStore::parse(&claro.to_ini_string());
        // Tres secretos en claro con valor (el PIN vacío no cuenta).
        assert_eq!(abrir(&mut leido), 3);
        assert_eq!(leido, claro);
    }

    #[test]
    fn un_valor_roto_se_descarta() {
        let mut s = IniStore::new();
        s.set_raw_value("settings/psn_refresh_token", format!("{MARCA}no-es-base64!"));
        s.set_value("settings/audio_volume", Value::Int(50));
        abrir(&mut s);
        assert!(!s.contains("settings/psn_refresh_token"));
        assert!(s.contains("settings/audio_volume"));
    }

    #[test]
    fn escribir_y_leer_un_archivo() {
        let dir = std::env::temp_dir().join(format!(
            "axolot-secretos-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let ruta = dir.join("settings.ini");
        let claro = ejemplo();
        escribir(&ruta, &claro).unwrap();
        assert!(!dir.join("settings.ini.tmp").exists());
        let en_disco = std::fs::read_to_string(&ruta).unwrap();
        if cfg!(windows) {
            assert!(!en_disco.contains("token-de-prueba"));
        }
        assert_eq!(leer(&ruta).unwrap(), claro);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Linux: the same, with the key in a (fake) keyring, and above all what happens when the
    /// keyring is not there.
    #[cfg(not(windows))]
    mod con_llavero {
        use std::sync::atomic::Ordering;

        use super::super::*;
        use crate::hosts::{HostMac, RegisteredHost};
        use crate::ini::Value;
        use crate::llavero::pruebas::Falso;
        use crate::llavero::{Cofre, MARCA as MARCA_LLAVERO};

        fn carpeta(nombre: &str) -> std::path::PathBuf {
            let dir = std::env::temp_dir().join(format!(
                "axolot-llavero-{nombre}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            dir
        }

        fn consola(ultimo: u8, apodo: &str) -> RegisteredHost {
            let mut h = RegisteredHost::default();
            h.server_mac = HostMac::new([0xd4, 0xf7, 0xd5, 0x11, 0xfa, ultimo]);
            h.server_nickname = apodo.into();
            h.rp_regist_key = [ultimo; crate::hosts::CHIAKI_SESSION_AUTH_SIZE];
            h.rp_key = [ultimo; 0x10];
            h.console_pin = format!("{ultimo}{ultimo}{ultimo}{ultimo}");
            h
        }

        /// An account and two consoles, as the app writes them.
        fn ajustes(consolas: &[RegisteredHost]) -> IniStore {
            let mut s = IniStore::new();
            s.set_value("settings/audio_volume", Value::Int(80));
            s.set_value("settings/psn_refresh_token", Value::Str("token-de-prueba".into()));
            s.set_value("settings/psn_auth_token", Value::Str("otro-token".into()));
            s.set_value("settings/psn_account_id", Value::Str("AAECAwQFBgc=".into()));
            s.write_array("registered_hosts", consolas.iter().map(|h| h.save_to_items()));
            s
        }

        /// What the app has in memory after reading `store`, written back: the consoles that
        /// came without their keys are written with zeros, the account without tokens with "".
        fn como_lo_reescribe_la_app(store: &IniStore) -> IniStore {
            let consolas: Vec<RegisteredHost> = (1..=store.int_or("registered_hosts/size", 0))
                .map(|i| RegisteredHost::load_from(store, &format!("registered_hosts/{i}")))
                .collect();
            let mut s = IniStore::new();
            s.set_value("settings/audio_volume", Value::Int(80));
            for k in ["settings/psn_refresh_token", "settings/psn_auth_token", "settings/psn_account_id"] {
                s.set_value(k, Value::Str(store.string_or(k, "")));
            }
            s.write_array("registered_hosts", consolas.iter().map(|h| h.save_to_items()));
            s
        }

        fn secretos_de(texto: &str) -> Vec<&str> {
            texto.lines().filter(|l| l.contains(MARCA_LLAVERO)).collect()
        }

        #[test]
        fn los_secretos_en_claro_se_cifran_al_guardar() {
            let dir = carpeta("migrar");
            let ruta = dir.join("settings.ini");
            let claro = ajustes(&[consola(1, "Sala"), consola(2, "Cuarto")]);
            // A file from before: everything in clear text.
            escribir_con_cofre(&mut Cofre::default(), &ruta, &claro).unwrap();
            let viejo = std::fs::read_to_string(&ruta).unwrap();
            assert!(viejo.contains("token-de-prueba") && !viejo.contains(MARCA_LLAVERO));

            let llavero = Falso::default();
            let mut cofre = llavero.cofre();
            let leido = leer_con_cofre(&mut cofre, &ruta).unwrap();
            assert_eq!(leido, claro);
            // Reading alone does not ask the keyring for anything: there is nothing to open.
            assert_eq!(llavero.pedidos.load(Ordering::SeqCst), 0);
            escribir_con_cofre(&mut cofre, &ruta, &leido).unwrap();

            let nuevo = std::fs::read_to_string(&ruta).unwrap();
            for secreto in ["token-de-prueba", "otro-token", "AAECAwQFBgc=", "1111", "2222"] {
                assert!(!nuevo.contains(secreto), "{secreto} is still in clear text");
            }
            // Three of the account and three for each console (the Wi-Fi key is empty: there is
            // nothing to encrypt).
            assert_eq!(secretos_de(&nuevo).len(), 3 + 3 * 2);
            // What is not a secret stays readable.
            assert!(nuevo.contains("audio_volume=80") && nuevo.contains("server_nickname=Sala"));
            // Another run (another process) with the same keyring reads the same settings.
            assert_eq!(leer_con_cofre(&mut llavero.cofre(), &ruta).unwrap(), claro);
            std::fs::remove_dir_all(&dir).unwrap();
        }

        #[test]
        fn el_archivo_solo_lo_lee_su_dueno() {
            use std::os::unix::fs::PermissionsExt;
            let dir = carpeta("permisos");
            let ruta = dir.join("settings.ini");
            escribir_con_cofre(&mut Cofre::default(), &ruta, &ajustes(&[])).unwrap();
            let modo = std::fs::metadata(&ruta).unwrap().permissions().mode();
            assert_eq!(modo & 0o777, 0o600);
            std::fs::remove_dir_all(&dir).unwrap();
        }

        #[test]
        fn con_el_llavero_bloqueado_no_se_pierde_nada() {
            let dir = carpeta("bloqueado");
            let ruta = dir.join("settings.ini");
            let claro = ajustes(&[consola(1, "Sala"), consola(2, "Cuarto")]);
            let llavero = Falso::default();
            escribir_con_cofre(&mut llavero.cofre(), &ruta, &claro).unwrap();
            let cifrado = std::fs::read_to_string(&ruta).unwrap();

            // The next run: the keyring is locked and the user cancels the prompt.
            *llavero.falla.lock().unwrap() = Some("the prompt was dismissed".into());
            llavero.pedidos.store(0, Ordering::SeqCst);
            let mut cofre = llavero.cofre();
            let leido = leer_con_cofre(&mut cofre, &ruta).unwrap();
            // In memory there is no account and the consoles have no keys...
            assert!(!leido.contains("settings/psn_refresh_token"));
            assert!(!leido.contains("registered_hosts/1/rp_key"));
            assert_eq!(leido.string_or("registered_hosts/2/server_nickname", ""), "Cuarto");
            // ...and the app saves that, several times (zeros and empty strings for what it lacks).
            for _ in 0..3 {
                escribir_con_cofre(&mut cofre, &ruta, &como_lo_reescribe_la_app(&leido)).unwrap();
            }
            // Every encrypted value is in the file exactly as it was.
            let despues = std::fs::read_to_string(&ruta).unwrap();
            let (mut antes, mut ahora) = (secretos_de(&cifrado), secretos_de(&despues));
            antes.sort_unstable();
            ahora.sort_unstable();
            assert_eq!(antes, ahora);
            assert_eq!(ahora.len(), 3 + 3 * 2);
            // The keyring was asked once in the whole run, not once per value or per save.
            assert_eq!(llavero.pedidos.load(Ordering::SeqCst), 1);

            // Later the keyring is there again: everything is back.
            *llavero.falla.lock().unwrap() = None;
            assert_eq!(leer_con_cofre(&mut llavero.cofre(), &ruta).unwrap(), claro);
            std::fs::remove_dir_all(&dir).unwrap();
        }

        #[test]
        fn lo_que_el_usuario_pone_de_nuevo_gana() {
            let dir = carpeta("nuevo");
            let ruta = dir.join("settings.ini");
            let llavero = Falso::default();
            escribir_con_cofre(&mut llavero.cofre(), &ruta, &ajustes(&[consola(1, "Sala")])).unwrap();

            *llavero.falla.lock().unwrap() = Some("locked".into());
            let mut cofre = llavero.cofre();
            let leido = leer_con_cofre(&mut cofre, &ruta).unwrap();
            // The user signs in again while the keyring is locked.
            let mut cambiado = como_lo_reescribe_la_app(&leido);
            cambiado.set_value("settings/psn_refresh_token", Value::Str("token-nuevo".into()));
            escribir_con_cofre(&mut cofre, &ruta, &cambiado).unwrap();
            let texto = std::fs::read_to_string(&ruta).unwrap();
            // The new token is there (in clear text: there is no key to encrypt it with); the
            // other secrets are still the encrypted ones.
            assert!(texto.contains("psn_refresh_token=token-nuevo"));
            assert_eq!(secretos_de(&texto).len(), 2 + 3);
            // A second save does not bring the old token back.
            escribir_con_cofre(&mut cofre, &ruta, &cambiado).unwrap();
            assert!(std::fs::read_to_string(&ruta).unwrap().contains("psn_refresh_token=token-nuevo"));

            // With the keyring back: the new token, the old rest, and the next save encrypts it.
            *llavero.falla.lock().unwrap() = None;
            let mut cofre = llavero.cofre();
            let leido = leer_con_cofre(&mut cofre, &ruta).unwrap();
            assert_eq!(leido.string_or("settings/psn_refresh_token", ""), "token-nuevo");
            assert_eq!(leido.string_or("settings/psn_auth_token", ""), "otro-token");
            assert_eq!(leido.byte_array("registered_hosts/1/rp_key"), Some(vec![1; 16]));
            escribir_con_cofre(&mut cofre, &ruta, &leido).unwrap();
            assert!(!std::fs::read_to_string(&ruta).unwrap().contains("token-nuevo"));
            std::fs::remove_dir_all(&dir).unwrap();
        }

        #[test]
        fn las_claves_siguen_a_su_consola_cuando_cambia_de_numero() {
            let dir = carpeta("numeros");
            let ruta = dir.join("settings.ini");
            let (sala, cuarto, oficina) = (consola(1, "Sala"), consola(2, "Cuarto"), consola(3, "Oficina"));
            let llavero = Falso::default();
            escribir_con_cofre(
                &mut llavero.cofre(),
                &ruta,
                &ajustes(&[sala.clone(), cuarto.clone(), oficina.clone()]),
            )
            .unwrap();

            // Keyring locked; the user removes the first console, so the others move up.
            *llavero.falla.lock().unwrap() = Some("locked".into());
            let mut cofre = llavero.cofre();
            let leido = leer_con_cofre(&mut cofre, &ruta).unwrap();
            let quedan: Vec<RegisteredHost> = (2..=3)
                .map(|i| RegisteredHost::load_from(&leido, &format!("registered_hosts/{i}")))
                .collect();
            let mut sin_sala = como_lo_reescribe_la_app(&leido);
            sin_sala.remove_prefix("registered_hosts/");
            sin_sala.write_array("registered_hosts", quedan.iter().map(|h| h.save_to_items()));
            escribir_con_cofre(&mut cofre, &ruta, &sin_sala).unwrap();
            // And saves once more, with the consoles already in their new places.
            let otra_vez = leer_con_cofre(&mut llavero.cofre(), &ruta).unwrap();
            escribir_con_cofre(&mut cofre, &ruta, &como_lo_reescribe_la_app(&otra_vez)).unwrap();

            // With the keyring back, each console has its own keys and the removed one is gone.
            *llavero.falla.lock().unwrap() = None;
            let final_ = leer_con_cofre(&mut llavero.cofre(), &ruta).unwrap();
            assert_eq!(final_, ajustes(&[cuarto, oficina]));
            std::fs::remove_dir_all(&dir).unwrap();
        }

        #[test]
        fn sin_llavero_todo_sigue_en_claro_y_despues_se_cifra() {
            let dir = carpeta("sin");
            let ruta = dir.join("settings.ini");
            let claro = ajustes(&[consola(1, "Sala")]);
            // No Secret Service at all (a minimal window manager, a server).
            let ausente = Falso::default();
            *ausente.falla.lock().unwrap() = Some("org.freedesktop.secrets is not there".into());
            let mut cofre = ausente.cofre();
            for _ in 0..3 {
                escribir_con_cofre(&mut cofre, &ruta, &claro).unwrap();
                assert_eq!(leer_con_cofre(&mut cofre, &ruta).unwrap(), claro);
            }
            assert!(std::fs::read_to_string(&ruta).unwrap().contains("token-de-prueba"));
            assert_eq!(ausente.pedidos.load(Ordering::SeqCst), 1);
            // The day there is a keyring, the first save encrypts.
            let llavero = Falso::default();
            let mut cofre = llavero.cofre();
            let leido = leer_con_cofre(&mut cofre, &ruta).unwrap();
            escribir_con_cofre(&mut cofre, &ruta, &leido).unwrap();
            assert!(!std::fs::read_to_string(&ruta).unwrap().contains("token-de-prueba"));
            assert_eq!(leer_con_cofre(&mut llavero.cofre(), &ruta).unwrap(), claro);
            std::fs::remove_dir_all(&dir).unwrap();
        }

        #[test]
        fn con_otra_clave_los_valores_se_guardan_no_se_tiran() {
            let dir = carpeta("otra");
            let ruta = dir.join("settings.ini");
            let claro = ajustes(&[consola(1, "Sala")]);
            let llavero = Falso::default();
            escribir_con_cofre(&mut llavero.cofre(), &ruta, &claro).unwrap();
            let cifrado = std::fs::read_to_string(&ruta).unwrap();
            // Another keyring, with another key (the user's keyring was recreated, or the file
            // came from a backup): nothing opens, and nothing is deleted.
            let otro = Falso::default();
            let mut cofre = otro.cofre();
            cofre.cifrar("x", "y").unwrap();
            let leido = leer_con_cofre(&mut cofre, &ruta).unwrap();
            assert!(!leido.contains("settings/psn_refresh_token"));
            escribir_con_cofre(&mut cofre, &ruta, &como_lo_reescribe_la_app(&leido)).unwrap();
            let (mut antes, mut ahora) = (
                secretos_de(&cifrado).join("\n"),
                std::fs::read_to_string(&ruta).unwrap(),
            );
            ahora = secretos_de(&ahora).join("\n");
            let ordenar = |s: &str| {
                let mut v: Vec<String> = s.lines().map(str::to_owned).collect();
                v.sort_unstable();
                v
            };
            assert_eq!(ordenar(&antes), ordenar(&ahora));
            antes.clear();
            // The original keyring still opens them.
            assert_eq!(leer_con_cofre(&mut llavero.cofre(), &ruta).unwrap(), claro);
            std::fs::remove_dir_all(&dir).unwrap();
        }

        #[test]
        fn un_archivo_de_windows_no_se_puede_abrir_aqui() {
            // DPAPI values only open for that Windows user: they are dropped, as before.
            let mut s = IniStore::new();
            s.set_raw_value("settings/psn_refresh_token", format!("{MARCA}AAAA"));
            s.set_value("settings/audio_volume", Value::Int(50));
            let dir = carpeta("dpapi");
            let ruta = dir.join("settings.ini");
            std::fs::write(&ruta, s.to_ini_string()).unwrap();
            let leido = leer_con_cofre(&mut Falso::default().cofre(), &ruta).unwrap();
            assert!(!leido.contains("settings/psn_refresh_token"));
            assert!(leido.contains("settings/audio_volume"));
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }
}
