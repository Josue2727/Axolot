//! La cuenta Xbox guardada en la carpeta `data`, cifrada con DPAPI: solo tu usuario de Windows
//! en esta PC la puede leer. El refresh token da acceso a la cuenta Microsoft, por eso no va en
//! `settings.ini` como los tokens de PSN.

use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// Nombre del archivo dentro de la carpeta `data`.
pub const ARCHIVO: &str = "xbox-cuenta.bin";

/// Lo que se guarda. `Debug` no muestra el token.
#[derive(Clone, Serialize, Deserialize)]
pub struct CuentaGuardada {
    pub refresh_token: String,
    #[serde(default)]
    pub gamertag: String,
}

impl fmt::Debug for CuentaGuardada {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CuentaGuardada").finish_non_exhaustive()
    }
}

/// Si hay una cuenta guardada (sin descifrarla).
pub fn hay_cuenta(ruta: &Path) -> bool {
    ruta.is_file()
}

/// Lee y descifra la cuenta, o [`Error::SinCuenta`] si no hay.
pub fn cargar(ruta: &Path) -> Result<CuentaGuardada> {
    let cifrado = match std::fs::read(ruta) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(Error::SinCuenta),
        Err(e) => return Err(Error::Guardado(e.to_string())),
    };
    let claro = dpapi::descifrar(&cifrado)?;
    serde_json::from_slice(&claro).map_err(|e| Error::Guardado(e.to_string()))
}

/// Cifra y guarda la cuenta (escribe a un temporal y lo renombra).
pub fn guardar(ruta: &Path, cuenta: &CuentaGuardada) -> Result<()> {
    let claro = serde_json::to_vec(cuenta).map_err(|e| Error::Guardado(e.to_string()))?;
    let cifrado = dpapi::cifrar(&claro)?;
    let temporal = ruta.with_extension("tmp");
    std::fs::write(&temporal, cifrado).map_err(|e| Error::Guardado(e.to_string()))?;
    std::fs::rename(&temporal, ruta).map_err(|e| Error::Guardado(e.to_string()))
}

/// Borra la cuenta guardada (cerrar sesión). No es error si no había.
pub fn borrar(ruta: &Path) -> Result<()> {
    match std::fs::remove_file(ruta) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(Error::Guardado(e.to_string())),
    }
}

#[cfg(windows)]
mod dpapi {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };
    use windows::core::w;

    use crate::{Error, Result};

    /// Entropía fija: otra app con DPAPI del mismo usuario no lo descifra por accidente.
    const ENTROPIA: &[u8] = b"Axolot/xbox-cuenta/1";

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

    pub fn cifrar(claro: &[u8]) -> Result<Vec<u8>> {
        let entrada = blob(claro);
        let entropia = blob(ENTROPIA);
        let mut salida = CRYPT_INTEGER_BLOB::default();
        // SAFETY: los blobs apuntan a slices vivos durante la llamada; `salida` la llena DPAPI.
        unsafe {
            CryptProtectData(
                &entrada,
                w!("Axolot Xbox"),
                Some(&entropia),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut salida,
            )
        }
        .map_err(|e| Error::Guardado(e.to_string()))?;
        Ok(tomar(salida))
    }

    pub fn descifrar(cifrado: &[u8]) -> Result<Vec<u8>> {
        let entrada = blob(cifrado);
        let entropia = blob(ENTROPIA);
        let mut salida = CRYPT_INTEGER_BLOB::default();
        // SAFETY: igual que en `cifrar`.
        unsafe {
            CryptUnprotectData(
                &entrada,
                None,
                Some(&entropia),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut salida,
            )
        }
        .map_err(|e| Error::Guardado(e.to_string()))?;
        Ok(tomar(salida))
    }
}

#[cfg(not(windows))]
mod dpapi {
    use crate::{Error, Result};

    pub fn cifrar(_: &[u8]) -> Result<Vec<u8>> {
        Err(Error::Guardado("only on Windows".into()))
    }

    pub fn descifrar(_: &[u8]) -> Result<Vec<u8>> {
        Err(Error::Guardado("only on Windows".into()))
    }
}

#[cfg(all(test, windows))]
mod pruebas {
    use super::*;

    #[test]
    fn guarda_cifrado_y_lo_vuelve_a_leer() {
        let carpeta = std::env::temp_dir().join(format!("axolot-xbox-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).unwrap();
        let ruta = carpeta.join(ARCHIVO);
        assert!(!hay_cuenta(&ruta));
        assert!(matches!(cargar(&ruta), Err(Error::SinCuenta)));

        let cuenta = CuentaGuardada {
            refresh_token: "M.C5_prueba-que-no-sale-en-claro".into(),
            gamertag: "Ajolote".into(),
        };
        guardar(&ruta, &cuenta).unwrap();
        assert!(hay_cuenta(&ruta));
        let bytes = std::fs::read(&ruta).unwrap();
        assert!(
            !bytes.windows(6).any(|w| w == b"prueba"),
            "el archivo no debe tener el token en claro"
        );
        let leida = cargar(&ruta).unwrap();
        assert_eq!(leida.refresh_token, cuenta.refresh_token);
        assert_eq!(leida.gamertag, "Ajolote");
        assert!(!format!("{leida:?}").contains("prueba"));

        borrar(&ruta).unwrap();
        borrar(&ruta).unwrap();
        assert!(!hay_cuenta(&ruta));
        std::fs::remove_dir_all(&carpeta).unwrap();
    }

    #[test]
    fn un_archivo_ajeno_no_se_descifra() {
        let carpeta =
            std::env::temp_dir().join(format!("axolot-xbox-ajeno-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).unwrap();
        let ruta = carpeta.join(ARCHIVO);
        std::fs::write(&ruta, b"no es dpapi").unwrap();
        assert!(matches!(cargar(&ruta), Err(Error::Guardado(_))));
        std::fs::remove_dir_all(&carpeta).unwrap();
    }
}
