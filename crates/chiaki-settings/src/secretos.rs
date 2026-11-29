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
//! - **Otros sistemas:** todavía sin cifrar; el archivo se escribe solo legible por su dueño
//!   (permisos 0600). El llavero del escritorio (Secret Service) queda para después: si no se
//!   puede abrir un momento (se cancela el desbloqueo), el guardado siguiente perdería las
//!   claves de las consolas, y eso hay que resolverlo y probarlo en un Linux de verdad.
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
    bruto.starts_with(MARCA)
}

/// Lo que hay que escribir en el disco: una copia con los secretos cifrados. Los que ya vienen
/// cifrados (o vacíos) quedan igual.
pub fn sellar(store: &IniStore) -> std::io::Result<IniStore> {
    let mut v = Vec::with_capacity(store.entries().len());
    for (k, bruto) in store.entries() {
        if es_secreta(k) && !bruto.is_empty() && !esta_cifrado(bruto) {
            let cifrado = sistema::cifrar(k, bruto.as_bytes()).map_err(|e| {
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
    let texto = std::fs::read_to_string(ruta)?;
    let mut s = IniStore::parse(&texto);
    let en_claro = abrir(&mut s);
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
    let texto = sellar(store)?.to_ini_string();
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
    /// Sin llavero todavía: el valor queda como estaba (el archivo, solo para su dueño).
    pub fn cifrar(_clave: &str, claro: &[u8]) -> Result<String, std::string::FromUtf8Error> {
        String::from_utf8(claro.to_vec())
    }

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
}
