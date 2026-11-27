// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Traducciones de Axolot.
//!
//! Cada idioma es una carpeta `locales/<código>/` (BCP 47: `en`, `es-419`, `pt-BR`…) con un
//! archivo `.toml` por parte de la app (`general.toml`, `inicio.toml`, `capturadora.toml`…),
//! con tablas por pantalla y claves con el texto:
//!
//! ```toml
//! [language]
//! name = "Español (Latinoamérica)"
//!
//! [home]
//! welcome = "¡Qué onda! Tus juegos están más cerca de lo que crees."
//! consoles = "{n} consolas"
//! ```
//!
//! En el código se usa la clave completa con [`t!`]: `t!("home.welcome")` o
//! `t!("home.consoles", n = 3)`. Si falta en el idioma elegido se usa el inglés, y si
//! tampoco está, la clave (así se ve qué falta). Las pruebas exigen que `en` y `es-419`
//! tengan las mismas claves y los mismos `{marcadores}`.
//!
//! Para añadir un idioma: copia la carpeta `locales/en/` con el código nuevo y tradúcela.
//! `build.rs` la incrusta sola; aparece en Ajustes → Apariencia → Idioma. Ver
//! `docs/TRANSLATING.md`.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::LazyLock;

include!(concat!(env!("OUT_DIR"), "/idiomas.rs"));

/// Idioma de referencia: todas las claves deben estar aquí.
pub const BASE: &str = "en";

/// Un idioma cargado.
#[derive(Debug)]
pub struct Idioma {
    /// Código BCP 47 (nombre del archivo).
    pub id: &'static str,
    /// Nombre en su propio idioma (`[language] name`).
    pub nombre: String,
    textos: HashMap<String, String>,
}

impl Idioma {
    fn texto(&self, clave: &str) -> Option<&str> {
        self.textos.get(clave).map(String::as_str)
    }

    /// Todas las claves (para las pruebas y para quien traduce).
    pub fn claves(&self) -> impl Iterator<Item = &str> {
        self.textos.keys().map(String::as_str)
    }
}

/// Aplana `[a] b = "x"` a `a.b = "x"`.
fn aplanar(prefijo: &str, tabla: &toml::Table, salida: &mut HashMap<String, String>) {
    for (k, v) in tabla {
        let clave = if prefijo.is_empty() {
            k.clone()
        } else {
            format!("{prefijo}.{k}")
        };
        match v {
            toml::Value::String(s) => {
                salida.insert(clave, s.clone());
            }
            toml::Value::Table(t) => aplanar(&clave, t, salida),
            otro => {
                salida.insert(clave, otro.to_string());
            }
        }
    }
}

fn cargar(id: &'static str, partes: &[(&str, &str)]) -> Result<Idioma, String> {
    let mut textos = HashMap::new();
    for (archivo, texto) in partes {
        let tabla: toml::Table = texto
            .parse()
            .map_err(|e| format!("locales/{id}/{archivo}: {e}"))?;
        let mut nuevos = HashMap::new();
        aplanar("", &tabla, &mut nuevos);
        if let Some(k) = nuevos.keys().find(|k| textos.contains_key(*k)) {
            return Err(format!(
                "locales/{id}/{archivo}: «{k}» ya está en otro archivo"
            ));
        }
        textos.extend(nuevos);
    }
    let nombre = textos
        .get("language.name")
        .cloned()
        .unwrap_or_else(|| id.to_owned());
    Ok(Idioma { id, nombre, textos })
}

static IDIOMAS: LazyLock<Vec<Idioma>> = LazyLock::new(|| {
    let mut v: Vec<Idioma> = ARCHIVOS
        .iter()
        .filter_map(|(id, t)| match cargar(id, t) {
            Ok(i) => Some(i),
            Err(e) => {
                // Un archivo roto no tumba la app: se queda en inglés.
                eprintln!("traducciones: {e}");
                None
            }
        })
        .collect();
    // El inglés primero (el de respaldo).
    v.sort_by_key(|i| (i.id != BASE, i.id));
    v
});

static ACTUAL: AtomicUsize = AtomicUsize::new(0);

/// Idiomas disponibles (el inglés primero).
pub fn idiomas() -> &'static [Idioma] {
    &IDIOMAS
}

/// El idioma en uso.
pub fn actual() -> &'static Idioma {
    let v = idiomas();
    &v[ACTUAL
        .load(Ordering::Relaxed)
        .min(v.len().saturating_sub(1))]
}

fn base() -> &'static Idioma {
    &idiomas()[0]
}

/// Elige el idioma que mejor encaja con un código: exacto (`es-419`), luego otro del mismo
/// idioma (`es-GT` → `es-419`) y si no, inglés.
pub fn mejor(codigo: &str) -> usize {
    let codigo = codigo.trim().replace('_', "-");
    let v = idiomas();
    if let Some(i) = v.iter().position(|x| x.id.eq_ignore_ascii_case(&codigo)) {
        return i;
    }
    let lengua = codigo.split('-').next().unwrap_or("");
    v.iter()
        .position(|x| {
            !lengua.is_empty()
                && x.id
                    .split('-')
                    .next()
                    .is_some_and(|l| l.eq_ignore_ascii_case(lengua))
        })
        .unwrap_or(0)
}

/// Idioma de la interfaz de Windows (p. ej. `es-MX`), si se puede leer.
pub fn del_sistema() -> Option<String> {
    #[cfg(windows)]
    {
        use windows::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
        let mut buf = [0u16; 85];
        // SAFETY: búfer local del tamaño máximo de un nombre de configuración regional.
        let n =
            unsafe { LCIDToLocaleName(u32::from(GetUserDefaultUILanguage()), Some(&mut buf), 0) };
        if n > 1 {
            return Some(String::from_utf16_lossy(&buf[..n as usize - 1]));
        }
    }
    std::env::var("LANG")
        .ok()
        .map(|l| l.split('.').next().unwrap_or("").to_owned())
        .filter(|l| !l.is_empty() && l != "C" && l != "POSIX")
}

/// Cambia de idioma. Vacío o `auto` sigue al de Windows.
pub fn usar(codigo: &str) {
    let codigo = codigo.trim();
    let i = if codigo.is_empty() || codigo.eq_ignore_ascii_case("auto") {
        mejor(&del_sistema().unwrap_or_default())
    } else {
        mejor(codigo)
    };
    ACTUAL.store(i, Ordering::Relaxed);
}

/// Texto de una clave en el idioma actual (o en inglés, o la propia clave).
pub fn t(clave: &'static str) -> &'static str {
    actual()
        .texto(clave)
        .or_else(|| base().texto(clave))
        .unwrap_or(clave)
}

/// Como [`t`] pero cambiando cada `{nombre}` por su valor.
pub fn tf(clave: &'static str, args: &[(&str, &dyn Display)]) -> String {
    let mut s = t(clave).to_owned();
    for (n, v) in args {
        s = s.replace(&format!("{{{n}}}"), &v.to_string());
    }
    s
}

/// `t!("clave")` → `&'static str`; `t!("clave", n = 3, nombre = x)` → `String`.
#[macro_export]
macro_rules! t {
    ($clave:literal) => {
        $crate::t($clave)
    };
    ($clave:literal, $($n:ident = $v:expr),+ $(,)?) => {
        $crate::tf($clave, &[$((stringify!($n), &$v as &dyn ::std::fmt::Display)),+])
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn marcadores(s: &str) -> BTreeSet<String> {
        let mut v = BTreeSet::new();
        let mut resto = s;
        while let Some(i) = resto.find('{') {
            let Some(j) = resto[i..].find('}') else { break };
            v.insert(resto[i + 1..i + j].to_owned());
            resto = &resto[i + j + 1..];
        }
        v
    }

    #[test]
    fn los_archivos_cargan_y_el_ingles_va_primero() {
        assert_eq!(
            idiomas().len(),
            ARCHIVOS.len(),
            "algún locales/*/*.toml no se pudo leer"
        );
        assert_eq!(idiomas()[0].id, BASE);
        for i in idiomas() {
            assert!(
                i.texto("language.name").is_some(),
                "{}: falta [language] name",
                i.id
            );
        }
    }

    /// Las traducciones completas (en, es-419) tienen las mismas claves y marcadores. Las de
    /// la comunidad pueden estar a medias (lo que falte sale en inglés), pero sin claves de
    /// más ni marcadores distintos.
    #[test]
    fn claves_y_marcadores_coinciden() {
        let en = base();
        for i in idiomas() {
            for k in i.claves() {
                let base = en.texto(k);
                assert!(
                    base.is_some(),
                    "{}: clave «{k}» que no está en en.toml",
                    i.id
                );
                assert_eq!(
                    marcadores(i.texto(k).unwrap()),
                    marcadores(base.unwrap()),
                    "{}: marcadores distintos en «{k}»",
                    i.id
                );
            }
            if i.id == "es-419" {
                let faltan: Vec<&str> = en.claves().filter(|k| i.texto(k).is_none()).collect();
                assert!(faltan.is_empty(), "es-419: faltan {faltan:?}");
            }
        }
    }

    #[test]
    fn elige_el_mas_parecido() {
        let id = |c: &str| idiomas()[mejor(c)].id;
        assert_eq!(id("es-419"), "es-419");
        assert_eq!(id("es-GT"), "es-419");
        assert_eq!(id("es_MX"), "es-419");
        assert_eq!(id("ES"), "es-419");
        assert_eq!(id("en-US"), "en");
        assert_eq!(id("ja-JP"), "en");
        assert_eq!(id(""), "en");
    }

    #[test]
    fn texto_con_respaldo_y_marcadores() {
        // Un solo test cambia el idioma global (los tests corren en paralelo).
        usar("es-419");
        assert_eq!(actual().id, "es-419");
        assert_eq!(t!("language.name"), "Español (Latinoamérica)");
        assert_eq!(t("no.existe"), "no.existe");
        usar("en");
        assert_eq!(t!("language.name"), "English");
        assert_eq!(tf("no.{n}", &[("n", &3)]), "no.3");
    }
}
