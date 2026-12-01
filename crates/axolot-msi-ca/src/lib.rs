//! Acción personalizada del `.msi` de Axolot (tipo 1, guardada en la tabla `Binary`): pone
//! `AX_LANGID_UI` con el idioma de la interfaz de Windows del usuario
//! (`GetUserDefaultUILanguage`). Windows Installer solo trae `UserLanguageID`, que es el
//! formato regional; el `.msi` sale en el idioma de la pantalla, como la app.
//!
//! Mínima a propósito: sin dependencias, sin reservar memoria y sin pánicos que crucen la
//! frontera con Windows Installer. Si algo falla devuelve igual `ERROR_SUCCESS` sin poner la
//! propiedad, y el `.msi` sigue como antes (`AX_LANGID_UI = [UserLanguageID]`).
//!
//! `axolot-setup` la compila con `rustc` en su `build.rs` (CRT estática: no depende de
//! `VCRUNTIME140.dll`) y la mete en el `.msi`. Ver docs/IDIOMAS.md.

/// La propiedad que pone (con su cero final, en UTF-16).
pub const PROPIEDAD: [u16; 13] = ascii_utf16("AX_LANGID_UI");

/// Un texto ASCII en UTF-16 con ceros al final (para las llamadas `…W`).
const fn ascii_utf16<const N: usize>(texto: &str) -> [u16; N] {
    let b = texto.as_bytes();
    let mut o = [0u16; N];
    let mut i = 0;
    while i < b.len() {
        o[i] = b[i] as u16;
        i += 1;
    }
    o
}

/// Un LANGID en decimal, en UTF-16 y con su cero final (`1041` → «1041»), sin reservar memoria:
/// así lo compara Windows Installer con un número en una condición (`AX_LANGID_UI=1041`).
pub fn decimal(mut n: u16, buf: &mut [u16; 6]) -> &[u16] {
    // Cinco cifras como mucho (65535) y el cero.
    let mut i = buf.len() - 1;
    buf[i] = 0;
    loop {
        i -= 1;
        buf[i] = u16::from(b'0') + n % 10;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    &buf[i..]
}

#[cfg(windows)]
mod windows {
    #[link(name = "kernel32", kind = "raw-dylib")]
    unsafe extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }

    #[link(name = "msi", kind = "raw-dylib")]
    unsafe extern "system" {
        fn MsiSetPropertyW(sesion: u32, nombre: *const u16, valor: *const u16) -> u32;
    }

    /// El punto de entrada (columna Target de la acción). Devuelve siempre `ERROR_SUCCESS`: si
    /// no pudo poner la propiedad, la acción siguiente pone la de siempre.
    #[unsafe(no_mangle)]
    pub extern "system" fn AxIdiomaInterfaz(sesion: u32) -> u32 {
        // Un pánico no puede cruzar a Windows Installer.
        let _ = std::panic::catch_unwind(|| {
            // SAFETY: sin argumentos; solo lee el idioma de la sesión del usuario.
            let langid = unsafe { GetUserDefaultUILanguage() };
            if langid == 0 {
                return;
            }
            let mut buf = [0u16; 6];
            let valor = super::decimal(langid, &mut buf);
            // SAFETY: las dos cadenas terminan en cero y viven durante la llamada; `sesion` es
            // el handle que pasa Windows Installer.
            unsafe { MsiSetPropertyW(sesion, super::PROPIEDAD.as_ptr(), valor.as_ptr()) };
        });
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texto(v: &[u16]) -> String {
        assert_eq!(v.last(), Some(&0), "termina en cero");
        String::from_utf16(&v[..v.len() - 1]).unwrap()
    }

    #[test]
    fn langid_en_decimal() {
        let mut buf = [0u16; 6];
        for (n, t) in [(0, "0"), (7, "7"), (1033, "1033"), (1041, "1041"), (58378, "58378"), (u16::MAX, "65535")] {
            assert_eq!(texto(decimal(n, &mut buf)), t);
        }
    }

    #[test]
    fn nombre_de_la_propiedad() {
        assert_eq!(texto(&PROPIEDAD), "AX_LANGID_UI");
    }
}
