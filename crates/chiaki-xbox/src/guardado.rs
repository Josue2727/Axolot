//! La cuenta Xbox guardada en la carpeta `data`, cifrada con DPAPI: solo tu usuario de Windows
//! en esta PC la puede leer. El refresh token da acceso a la cuenta Microsoft, por eso no va en
//! `settings.ini` como los tokens de PSN.
//!
//! En Linux la cuenta va al llavero del escritorio (Secret Service, o el portal de secretos en
//! Flatpak) y el archivo solo marca que está ahí.
//!
//! Cada perfil de Axolot tiene su cuenta ([`archivo_de`]): el principal, [`ARCHIVO`]; los
//! demás, uno con su nombre (y en el llavero, su propia entrada).

use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// Nombre del archivo dentro de la carpeta `data` (la cuenta del perfil principal).
pub const ARCHIVO: &str = "xbox-cuenta.bin";

/// El archivo de la cuenta del perfil `perfil` (`""` = el principal, [`ARCHIVO`]). Lo que no
/// sea letra, número, `-` o `_` queda como `_`, para que el nombre sirva de archivo.
pub fn archivo_de(perfil: &str) -> String {
    if perfil.is_empty() {
        return ARCHIVO.to_owned();
    }
    let limpio: String = perfil
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("xbox-cuenta-{limpio}.bin")
}

/// Qué cuenta es, según el archivo (`xbox-cuenta` = la del principal).
fn cual(ruta: &Path) -> String {
    ruta.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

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
    let claro = almacen::descifrar(&cifrado, &cual(ruta))?;
    serde_json::from_slice(&claro).map_err(|e| Error::Guardado(e.to_string()))
}

/// Cifra y guarda la cuenta (escribe a un temporal y lo renombra).
pub fn guardar(ruta: &Path, cuenta: &CuentaGuardada) -> Result<()> {
    let claro = serde_json::to_vec(cuenta).map_err(|e| Error::Guardado(e.to_string()))?;
    let cifrado = almacen::cifrar(&claro, &cual(ruta))?;
    let temporal = ruta.with_extension("tmp");
    std::fs::write(&temporal, cifrado).map_err(|e| Error::Guardado(e.to_string()))?;
    std::fs::rename(&temporal, ruta).map_err(|e| Error::Guardado(e.to_string()))
}

/// Borra la cuenta guardada (cerrar sesión). No es error si no había.
pub fn borrar(ruta: &Path) -> Result<()> {
    match std::fs::remove_file(ruta) {
        // En Linux también sale del llavero.
        Ok(()) => almacen::olvidar(&cual(ruta)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(Error::Guardado(e.to_string())),
    }
}

#[cfg(windows)]
use dpapi as almacen;
#[cfg(target_os = "linux")]
use llavero as almacen;
#[cfg(not(any(windows, target_os = "linux")))]
use sin_almacen as almacen;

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

    pub fn cifrar(claro: &[u8], _cual: &str) -> Result<Vec<u8>> {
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

    pub fn descifrar(cifrado: &[u8], _cual: &str) -> Result<Vec<u8>> {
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

    /// Con DPAPI todo está en el archivo.
    pub fn olvidar(_cual: &str) -> Result<()> {
        Ok(())
    }
}

/// Linux: el JSON de la cuenta va al llavero con oo7 (como gpui): Secret Service por D-Bus, o
/// el archivo cifrado del portal de secretos si la app corre en Flatpak. El archivo de `data`
/// solo lleva [`llavero::MARCA`].
#[cfg(target_os = "linux")]
mod llavero {
    use futures_lite::future::block_on;

    use crate::{Error, Result};

    /// Lo que queda en el archivo: la cuenta está en el llavero.
    pub const MARCA: &[u8] = b"Axolot/xbox-cuenta/secret-service/1";
    const ETIQUETA: &str = "Axolot: Xbox account";
    /// Las pruebas usan otro tipo: nunca tocan la cuenta de verdad.
    const TIPO: &str = if cfg!(test) {
        "xbox-account-test"
    } else {
        "xbox-account"
    };

    /// El tipo de la entrada de la cuenta `cual` (ver [`super::cual`]).
    fn tipo(cual: &str) -> String {
        match cual.strip_prefix("xbox-cuenta-") {
            Some(perfil) => format!("{TIPO}:{perfil}"),
            None => TIPO.to_owned(),
        }
    }

    fn atributos(tipo: &str) -> Vec<(&str, &str)> {
        vec![("application", "axolot"), ("type", tipo)]
    }

    fn error(e: oo7::Error) -> Error {
        Error::Guardado(format!("keyring: {e}"))
    }

    /// El llavero, desbloqueado (si está bloqueado, el escritorio pide la contraseña).
    async fn abrir() -> Result<oo7::Keyring> {
        let llavero = oo7::Keyring::new().await.map_err(error)?;
        llavero.unlock().await.map_err(error)?;
        Ok(llavero)
    }

    pub fn cifrar(claro: &[u8], cual: &str) -> Result<Vec<u8>> {
        let tipo = tipo(cual);
        block_on(async {
            abrir()
                .await?
                .create_item(ETIQUETA, &atributos(&tipo), claro, true)
                .await
                .map_err(error)?;
            Ok(MARCA.to_vec())
        })
    }

    pub fn descifrar(guardado: &[u8], cual: &str) -> Result<Vec<u8>> {
        let tipo = tipo(cual);
        if guardado != MARCA {
            return Err(Error::Guardado(
                "the account file is not a keyring marker".into(),
            ));
        }
        block_on(async {
            let llavero = abrir().await?;
            // Sin el secreto (llavero borrado o de otro usuario) hay que iniciar sesión otra vez.
            let item = llavero
                .search_items(&atributos(&tipo))
                .await
                .map_err(error)?
                .into_iter()
                .next()
                .ok_or(Error::SinCuenta)?;
            item.unlock().await.map_err(error)?;
            Ok(item.secret().await.map_err(error)?.as_bytes().to_vec())
        })
    }

    pub fn olvidar(cual: &str) -> Result<()> {
        let tipo = tipo(cual);
        block_on(async {
            abrir()
                .await?
                .delete(&atributos(&tipo))
                .await
                .map_err(error)
        })
    }
}

/// Ni Windows ni Linux: todavía no hay dónde guardarla.
#[cfg(not(any(windows, target_os = "linux")))]
mod sin_almacen {
    use crate::{Error, Result};

    pub fn cifrar(_: &[u8], _: &str) -> Result<Vec<u8>> {
        Err(Error::Guardado(
            "no secure storage on this system yet".into(),
        ))
    }

    pub fn descifrar(_: &[u8], _: &str) -> Result<Vec<u8>> {
        Err(Error::Guardado(
            "no secure storage on this system yet".into(),
        ))
    }

    pub fn olvidar(_: &str) -> Result<()> {
        Ok(())
    }
}

/// En Linux: lo que no necesita el llavero, y la vuelta completa con un Secret Service de
/// verdad (`cargo test -- --ignored` en un escritorio con sesión; usa un tipo de prueba).
#[cfg(all(test, target_os = "linux"))]
mod pruebas_linux {
    use super::*;

    fn carpeta(nombre: &str) -> std::path::PathBuf {
        let c = std::env::temp_dir().join(format!("axolot-xbox-{nombre}-{}", std::process::id()));
        std::fs::create_dir_all(&c).unwrap();
        c
    }

    #[test]
    fn un_archivo_ajeno_no_va_al_llavero() {
        let c = carpeta("ajeno");
        let ruta = c.join(ARCHIVO);
        std::fs::write(&ruta, b"no es la marca").unwrap();
        assert!(matches!(cargar(&ruta), Err(Error::Guardado(_))));
        std::fs::remove_dir_all(&c).unwrap();
    }

    #[test]
    #[ignore = "needs a Secret Service on the session bus"]
    fn guarda_en_el_llavero_y_lo_vuelve_a_leer() {
        let c = carpeta("llavero");
        let ruta = c.join(ARCHIVO);
        let cuenta = CuentaGuardada {
            refresh_token: "M.C5_prueba-que-no-sale-en-claro".into(),
            gamertag: "Ajolote".into(),
        };
        guardar(&ruta, &cuenta).unwrap();
        assert_eq!(std::fs::read(&ruta).unwrap(), llavero::MARCA);
        let leida = cargar(&ruta).unwrap();
        assert_eq!(leida.refresh_token, cuenta.refresh_token);
        assert_eq!(leida.gamertag, "Ajolote");
        borrar(&ruta).unwrap();
        assert!(!hay_cuenta(&ruta));
        // Sin el secreto en el llavero, hay que iniciar sesión otra vez.
        std::fs::write(&ruta, llavero::MARCA).unwrap();
        assert!(matches!(cargar(&ruta), Err(Error::SinCuenta)));
        std::fs::remove_dir_all(&c).unwrap();
    }
}

#[cfg(test)]
mod pruebas_archivo {
    use super::*;

    #[test]
    fn cada_perfil_tiene_su_archivo() {
        assert_eq!(archivo_de(""), ARCHIVO);
        assert_eq!(archivo_de("Ana"), "xbox-cuenta-Ana.bin");
        assert_eq!(archivo_de("José"), "xbox-cuenta-José.bin");
        // Nada que salga de la carpeta.
        assert_eq!(archivo_de("../a b"), "xbox-cuenta-___a_b.bin");
        assert_eq!(cual(Path::new("data/xbox-cuenta.bin")), "xbox-cuenta");
        assert_eq!(
            cual(Path::new("data/xbox-cuenta-Ana.bin")),
            "xbox-cuenta-Ana"
        );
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
