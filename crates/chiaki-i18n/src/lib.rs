// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Traducciones de Axolot.
//!
//! Cada idioma es una carpeta `locales/<código>/` (BCP 47: `en`, `es-419`, `pt-BR`…) con un
//! archivo `.toml` por parte de la app (`common.toml`, `home.toml`, `settings.toml`…),
//! con tablas por pantalla y claves con el texto:
//!
//! ```toml
//! [language]
//! name = "Español (Latinoamérica)"
//!
//! [home]
//! welcome = "¡Qué onda! Tu PS5 está a un clic."
//!
//! [consoles]
//! visible = "{shown} de {total} consolas a la vista"
//! ```
//!
//! En el código se usa la clave completa con [`t!`]: `t!("home.welcome")` o
//! `t!("consoles.visible", shown = 2, total = 3)`. Si falta en el idioma elegido se usa el
//! inglés, y si tampoco está, la clave (así se ve qué falta). Las pruebas exigen que los idiomas
//! completos ([`COMPLETOS`]) tengan las mismas claves que `en` y los mismos `{marcadores}`, y que
//! toda clave escrita
//! como `t!("…")` en el workspace exista en `en`.
//!
//! Extra: `locales-borrador/<código>/` tiene los idiomas traducidos con IA y sin revisión nativa
//! ([`Idioma::borrador`]). Se cargan igual que los otros; las pruebas les piden casi todas las
//! claves y los mismos marcadores. Cuando alguien nativo revisa uno, pasa a `locales/`.
//!
//! Como el idioma cambia en vivo, ningún texto traducible se guarda en un `const`/`static`:
//! se pide con `t!` al pintar.
//!
//! Para añadir un idioma: copia la carpeta `locales/en/` con el código nuevo y tradúcela.
//! `build.rs` la incrusta sola; aparece en Ajustes → Apariencia → Idioma. Ver
//! `docs/TRANSLATING.md`.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, OnceLock};

include!(concat!(env!("OUT_DIR"), "/idiomas.rs"));

/// Idioma de referencia: todas las claves deben estar aquí.
pub const BASE: &str = "en";

/// Traducciones completas (las pruebas exigen todas las claves). Las que se añadan después
/// pueden ir a medias: lo que falte sale en inglés.
pub const COMPLETOS: [&str; 6] = ["es-419", "de", "fr", "ja", "pt-BR", "zh-CN"];

/// Extra: parte de las claves de `en` que como mínimo tiene cada borrador (`locales-borrador/`).
/// Deja margen para que una función nueva llegue antes en inglés y en los [`COMPLETOS`].
pub const COBERTURA_MINIMA_BORRADOR: f64 = 0.98;

/// Extra: idiomas que se escriben de derecha a izquierda (subetiqueta principal BCP 47).
const DE_DERECHA_A_IZQUIERDA: [&str; 10] =
    ["ar", "fa", "ur", "he", "ps", "sd", "ug", "yi", "dv", "ckb"];

/// Extra: marca de derecha a izquierda (RLM, U+200F). No se ve; fija la dirección del párrafo.
pub const RLM: char = '\u{200F}';

/// Un idioma disponible. Sus textos se leen la primera vez que se piden: al abrir Axolot solo
/// se lee el idioma en uso (y el inglés si a ese le faltara algo), no todos.
#[derive(Debug)]
pub struct Idioma {
    /// Código BCP 47 (nombre del archivo).
    pub id: &'static str,
    /// Nombre en su propio idioma (`[language] name`).
    pub nombre: String,
    /// Extra: traducción automática sin revisión nativa (`locales-borrador/`).
    pub borrador: bool,
    partes: &'static [(&'static str, &'static str)],
    textos: OnceLock<HashMap<String, String>>,
}

/// Extra: ¿se escribe `codigo` de derecha a izquierda? (`ar`, `fa-IR`, `ur_PK`…)
pub fn es_rtl(codigo: &str) -> bool {
    let lengua = codigo.trim().split(['-', '_']).next().unwrap_or("");
    DE_DERECHA_A_IZQUIERDA
        .iter()
        .any(|l| l.eq_ignore_ascii_case(lengua))
}

/// Extra: en un idioma de derecha a izquierda, una línea con letras de ese alfabeto que empieza
/// con una latina o un `{marcador}` («{name} متصل», «Axolot موجود…») se leería de izquierda a
/// derecha, porque la dirección de un párrafo la decide su primera letra (UAX #9, reglas P2 y
/// P3; gpui hace lo mismo). Con una [`RLM`] delante se lee como el resto del idioma. `None` si no
/// hace falta.
fn con_direccion_rtl(texto: &str) -> Option<String> {
    use unicode_bidi::{bidi_class, get_base_direction, BidiClass, Direction};
    let mut cambiado = false;
    let lineas: Vec<String> = texto
        .split('\n')
        .map(|linea| {
            let rtl = linea
                .chars()
                .any(|c| matches!(bidi_class(c), BidiClass::R | BidiClass::AL));
            if rtl && get_base_direction(linea) == Direction::Ltr {
                cambiado = true;
                format!("{RLM}{linea}")
            } else {
                linea.to_owned()
            }
        })
        .collect();
    cambiado.then(|| lineas.join("\n"))
}

impl Idioma {
    /// Extra: ¿se escribe de derecha a izquierda? (árabe, persa, urdu…)
    pub fn rtl(&self) -> bool {
        es_rtl(self.id)
    }

    /// Los textos del idioma (se leen la primera vez). Un archivo roto no tumba la app: el
    /// idioma queda vacío y todo sale en inglés.
    fn textos(&self) -> &HashMap<String, String> {
        self.textos
            .get_or_init(|| match cargar(self.id, self.partes) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("translations: {e}");
                    HashMap::new()
                }
            })
    }

    fn texto(&self, clave: &str) -> Option<&str> {
        self.textos().get(clave).map(String::as_str)
    }

    /// Extra: el texto de `clave` en este idioma (o en inglés, o la propia clave), sin cambiar
    /// el idioma en uso. El instalador .msi lleva sus textos en varios idiomas a la vez.
    pub fn t(&'static self, clave: &'static str) -> &'static str {
        self.texto(clave)
            .or_else(|| base().texto(clave))
            .unwrap_or(clave)
    }

    /// Extra: ¿tiene este idioma su propia traducción de `clave` (sin caer al inglés)?
    pub fn tiene(&self, clave: &str) -> bool {
        self.texto(clave).is_some()
    }

    /// Todas las claves (para las pruebas y para quien traduce).
    pub fn claves(&self) -> impl Iterator<Item = &str> {
        self.textos().keys().map(String::as_str)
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

fn cargar(id: &str, partes: &[(&str, &str)]) -> Result<HashMap<String, String>, String> {
    let mut textos = HashMap::new();
    for (archivo, texto) in partes {
        let tabla: toml::Table = texto
            .parse()
            .map_err(|e| format!("locales/{id}/{archivo}: {e}"))?;
        let mut nuevos = HashMap::new();
        aplanar("", &tabla, &mut nuevos);
        if es_rtl(id) {
            for v in nuevos.values_mut() {
                if let Some(con_rlm) = con_direccion_rtl(v) {
                    *v = con_rlm;
                }
            }
        }
        if let Some(k) = nuevos.keys().find(|k| textos.contains_key(*k)) {
            return Err(format!(
                "locales/{id}/{archivo}: '{k}' is already defined in another file"
            ));
        }
        textos.extend(nuevos);
    }
    Ok(textos)
}

/// `[language] name` sin leer el idioma entero: solo el archivo (pequeño) que tiene esa tabla.
fn nombre_de(id: &str, partes: &[(&str, &str)]) -> String {
    partes
        .iter()
        .filter(|(_, texto)| texto.contains("[language]"))
        .find_map(|(_, texto)| {
            let tabla: toml::Table = texto.parse().ok()?;
            Some(tabla.get("language")?.get("name")?.as_str()?.to_owned())
        })
        .unwrap_or_else(|| id.to_owned())
}

static IDIOMAS: LazyLock<Vec<Idioma>> = LazyLock::new(|| {
    let mut v: Vec<Idioma> = ARCHIVOS
        .iter()
        .map(|(id, borrador, partes)| Idioma {
            id,
            nombre: nombre_de(id, partes),
            borrador: *borrador,
            partes,
            textos: OnceLock::new(),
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

/// Extra: lo que el sistema puede pedir con otro nombre que el de la carpeta: la escritura del
/// chino (`zh-Hant`, `zh-HK` → `zh-TW`; `zh-Hans`, `zh-SG`, `zh` → `zh-CN`) y códigos viejos o
/// de ISO 639-3 del mismo idioma (`tl` → `fil`, `jw` → `jv`, `in` → `id`, `iw` → `he`,
/// `mo` → `ro`, `zsm` → `ms`, `prs` → `fa`…).
/// `Some("")`: ese idioma en esa escritura no está (el panyabí de Pakistán se escribe con el
/// alfabeto árabe y el de aquí, en gurmukhi). `escritura` en minúsculas y `region` en mayúsculas.
fn equivalente(lengua: &str, escritura: &str, region: &str) -> Option<&'static str> {
    Some(match lengua {
        "zh" | "cmn" => {
            let tradicional = escritura == "hant"
                || (escritura.is_empty() && matches!(region, "TW" | "HK" | "MO"));
            if tradicional {
                "zh-TW"
            } else {
                "zh-CN"
            }
        }
        "pa" if escritura == "arab" || (escritura.is_empty() && region == "PK") => "",
        "tl" => "fil",
        "jw" => "jv",
        "in" => "id",
        "iw" => "he",
        "zsm" => "ms",
        "mo" => "ro",
        "pes" | "prs" => "fa",
        "arb" => "ar",
        "swh" => "sw",
        _ => return None,
    })
}

/// Elige el idioma que mejor encaja con un código: exacto (`es-419`), luego su equivalente
/// (`zh-HK` → `zh-TW`, `tl` → `fil`), luego otro del mismo idioma (`es-GT` → `es-419`) y si no,
/// inglés.
pub fn mejor(codigo: &str) -> usize {
    let codigo = codigo.trim().replace('_', "-");
    let v = idiomas();
    let exacto = |c: &str| v.iter().position(|x| x.id.eq_ignore_ascii_case(c));
    if let Some(i) = exacto(&codigo) {
        return i;
    }
    let mut subetiquetas = codigo.split('-');
    let mut lengua = subetiquetas.next().unwrap_or("").to_ascii_lowercase();
    let (mut escritura, mut region) = (String::new(), String::new());
    for s in subetiquetas {
        let letras = s.chars().all(|c| c.is_ascii_alphabetic());
        if s.len() == 4 && letras && escritura.is_empty() && region.is_empty() {
            escritura = s.to_ascii_lowercase();
        } else if region.is_empty()
            && ((s.len() == 2 && letras) || (s.len() == 3 && s.chars().all(|c| c.is_ascii_digit())))
        {
            region = s.to_ascii_uppercase();
        }
    }
    if let Some(otro) = equivalente(&lengua, &escritura, &region) {
        if otro.is_empty() {
            return 0;
        }
        if let Some(i) = exacto(otro) {
            return i;
        }
        lengua = otro.split('-').next().unwrap_or("").to_owned();
    }
    let lengua = lengua.as_str();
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
    // Linux y otros Unix: LANGUAGE > LC_ALL > LC_MESSAGES > LANG (`es_MX.UTF-8` → `es-MX`).
    #[cfg(not(windows))]
    if let Some(l) = locale_posix(&["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"]) {
        return Some(l);
    }
    std::env::var("LANG")
        .ok()
        .map(|l| l.split('.').next().unwrap_or("").to_owned())
        .filter(|l| !l.is_empty() && l != "C" && l != "POSIX")
}

/// Extra: formato regional de Windows (números, fechas; p. ej. `es-PR`), si se puede leer.
pub fn formato_regional() -> Option<String> {
    #[cfg(windows)]
    {
        use windows::Win32::Globalization::GetUserDefaultLocaleName;
        let mut buf = [0u16; 85];
        // SAFETY: búfer local del tamaño máximo de un nombre de configuración regional.
        let n = unsafe { GetUserDefaultLocaleName(&mut buf) };
        if n > 1 {
            return Some(String::from_utf16_lossy(&buf[..n as usize - 1]));
        }
    }
    // Linux y otros Unix: el formato de fechas y números.
    #[cfg(not(windows))]
    if let Some(l) = locale_posix(&["LC_ALL", "LC_TIME", "LC_NUMERIC", "LANG"]) {
        return Some(l);
    }
    None
}

/// Primer valor útil de esas variables de entorno, en el formato de Windows: `es_MX.UTF-8@euro`
/// → `es-MX`. `LANGUAGE` puede ser una lista (`es_MX:es`); se usa la primera. `C` y `POSIX` no
/// cuentan.
#[cfg(not(windows))]
fn locale_posix(variables: &[&str]) -> Option<String> {
    variables.iter().find_map(|v| {
        let valor = std::env::var(v).ok()?;
        let primero = valor.split(':').find(|s| !s.is_empty())?;
        normalizar_posix(primero)
    })
}

/// `es_MX.UTF-8@euro` → `es-MX`; `C`, `POSIX` y vacío → `None`.
#[cfg(any(not(windows), test))]
fn normalizar_posix(valor: &str) -> Option<String> {
    let base = valor.split(['.', '@']).next().unwrap_or("").trim();
    if base.is_empty() || base == "C" || base == "POSIX" {
        return None;
    }
    Some(base.replace('_', "-"))
}

/// Extra: el idioma de «Automático». Primero el de la pantalla de Windows si hay traducción
/// (que no sea el inglés base); si no, el del formato regional; si no, inglés. Así Windows en
/// inglés con formato regional `es-PR` sale en español (es-419), y en español sale en español.
pub fn elegir_auto(pantalla: Option<&str>, regional: Option<&str>) -> usize {
    let traducido = |c: Option<&str>| c.map(mejor).filter(|&i| i != 0);
    traducido(pantalla)
        .or_else(|| traducido(regional))
        .unwrap_or(0)
}

/// Cambia de idioma. Vacío o `auto` sigue al de Windows (ver [`elegir_auto`]).
pub fn usar(codigo: &str) {
    let codigo = codigo.trim();
    let i = if codigo.is_empty() || codigo.eq_ignore_ascii_case("auto") {
        elegir_auto(del_sistema().as_deref(), formato_regional().as_deref())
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

/// Extra: the text of a key built at run time (the release notes of a version: `novedades.v1_0_2`)
/// in the current language, or in English. `None` when not even English has it.
pub fn t_opcional(clave: &str) -> Option<&'static str> {
    actual().texto(clave).or_else(|| base().texto(clave))
}

/// Como [`t`] pero cambiando cada `{nombre}` por su valor.
pub fn tf(clave: &'static str, args: &[(&str, &dyn Display)]) -> String {
    let mut s = t(clave).to_owned();
    for (n, v) in args {
        s = s.replace(&format!("{{{n}}}"), &v.to_string());
    }
    s
}

/// Un texto ya traducido (un aviso para el usuario) en inglés, para el log: los logs van siempre
/// en inglés. Busca la clave que lo produjo en el idioma actual, también con `{marcadores}`
/// (lo que ocupaban se pasa al inglés igual, por si era otro texto traducido). Si no lo
/// reconoce, lo devuelve tal cual.
pub fn al_ingles(texto: &str) -> std::borrow::Cow<'_, str> {
    al_ingles_desde(actual(), texto, 2)
}

fn al_ingles_desde<'a>(idioma: &Idioma, texto: &'a str, hondo: u8) -> std::borrow::Cow<'a, str> {
    use std::borrow::Cow;
    if idioma.id == BASE || texto.is_empty() {
        return Cow::Borrowed(texto);
    }
    let textos = idioma.textos();
    // Primero el texto exacto; después las plantillas (en orden de clave, para que el
    // resultado no dependa del orden del HashMap).
    if let Some(clave) = textos
        .iter()
        .filter(|(_, v)| v.as_str() == texto)
        .map(|(k, _)| k)
        .min()
    {
        if let Some(en) = base().texto(clave) {
            return Cow::Owned(en.to_owned());
        }
    }
    let mut plantillas: Vec<(&String, &String)> =
        textos.iter().filter(|(_, v)| v.contains('{')).collect();
    plantillas.sort_unstable_by_key(|(k, _)| k.as_str());
    for (clave, plantilla) in plantillas {
        let Some(valores) = encajar(plantilla, texto) else {
            continue;
        };
        let Some(en) = base().texto(clave) else {
            continue;
        };
        let mut s = en.to_owned();
        for (nombre, valor) in valores {
            let valor = if hondo > 0 {
                al_ingles_desde(idioma, valor, hondo - 1)
            } else {
                Cow::Borrowed(valor)
            };
            s = s.replace(&format!("{{{nombre}}}"), &valor);
        }
        return Cow::Owned(s);
    }
    Cow::Borrowed(texto)
}

/// Si `texto` sale de `plantilla` («Clips: {error}»), lo que ocupa cada marcador. Exige algo de
/// texto fijo (una plantilla que es solo «{x}» encajaría con todo).
fn encajar<'a>(plantilla: &str, texto: &'a str) -> Option<Vec<(String, &'a str)>> {
    // Trozos: fijo, marcador, fijo, marcador, …, fijo.
    let mut fijos = Vec::new();
    let mut nombres = Vec::new();
    let mut resto = plantilla;
    while let Some(a) = resto.find('{') {
        let b = a + resto[a..].find('}')?;
        fijos.push(&resto[..a]);
        nombres.push(resto[a + 1..b].to_owned());
        resto = &resto[b + 1..];
    }
    fijos.push(resto);
    if fijos
        .iter()
        .map(|f| f.trim().chars().count())
        .sum::<usize>()
        < 3
    {
        return None;
    }
    let mut pos = texto.strip_prefix(fijos[0])?;
    let mut valores = Vec::with_capacity(nombres.len());
    for (i, nombre) in nombres.into_iter().enumerate() {
        let siguiente = fijos[i + 1];
        let ultimo = i + 2 == fijos.len();
        let fin = if ultimo {
            // El último fijo tiene que cerrar el texto.
            if !pos.ends_with(siguiente) {
                return None;
            }
            pos.len() - siguiente.len()
        } else if siguiente.is_empty() {
            // Dos marcadores seguidos: no se puede saber dónde corta.
            return None;
        } else {
            pos.find(siguiente)?
        };
        valores.push((nombre, &pos[..fin]));
        pos = &pos[fin + siguiente.len()..];
    }
    pos.is_empty().then_some(valores)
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

    fn espanol() -> &'static Idioma {
        idiomas().iter().find(|i| i.id == "es-419").unwrap()
    }

    #[test]
    fn avisos_al_ingles_para_el_log() {
        let es = espanol();
        // Texto exacto.
        assert_eq!(
            al_ingles_desde(es, "Clips: OBS no está abierto", 2),
            "Clips: OBS isn't open"
        );
        // Plantilla con un marcador que también estaba traducido.
        let es_error =
            "No se pudo agregar la escena de Axolot a OBS (Clips: OBS no está abierto). \
                        Activa obs-websocket en OBS › Herramientas o agrega tú una Captura de \
                        juego de axolot.exe";
        assert_eq!(
            al_ingles_desde(es, es_error, 2),
            "Axolot's scene couldn't be added to OBS (Clips: OBS isn't open). Turn on \
             obs-websocket in OBS › Tools, or add a Game Capture of axolot.exe yourself"
        );
        // Lo que no viene de una clave queda igual, y en inglés no se toca nada.
        assert_eq!(
            al_ingles_desde(es, "timeout (os error 10060)", 2),
            "timeout (os error 10060)"
        );
        assert_eq!(
            al_ingles_desde(base(), "Clips: OBS isn't open", 2),
            "Clips: OBS isn't open"
        );
    }

    #[test]
    fn encajar_plantillas() {
        let v = encajar("Clips: {error}", "Clips: sin disco").unwrap();
        assert_eq!(v, vec![("error".to_owned(), "sin disco")]);
        let v = encajar("De {a} a {b} fps", "De 30 a 60 fps").unwrap();
        assert_eq!(v, vec![("a".to_owned(), "30"), ("b".to_owned(), "60")]);
        assert!(encajar("De {a} a {b} fps", "De 30 a 60 Hz").is_none());
        assert!(encajar("Clips: {error}", "Otro: x").is_none());
        // Sin texto fijo suficiente no encaja (encajaría con todo).
        assert!(encajar("{a}", "lo que sea").is_none());
        assert!(encajar("{a} ({b})", "x (y)").is_none());
        // Dos marcadores seguidos: ambiguo.
        assert!(encajar("Hola {a}{b} mundo", "Hola xy mundo").is_none());
    }

    #[test]
    fn idioma_de_linux() {
        assert_eq!(normalizar_posix("es_MX.UTF-8").as_deref(), Some("es-MX"));
        assert_eq!(normalizar_posix("pt_BR@latin").as_deref(), Some("pt-BR"));
        assert_eq!(normalizar_posix("ja").as_deref(), Some("ja"));
        assert_eq!(normalizar_posix("C.UTF-8"), None);
        assert_eq!(normalizar_posix("POSIX"), None);
        assert_eq!(normalizar_posix(""), None);
        // El idioma así normalizado encuentra su traducción.
        assert_ne!(mejor("es-MX"), 0);
    }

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
            // Los textos se leen al pedirlos y un archivo roto deja el idioma vacío: aquí sí falla.
            if let Err(e) = cargar(i.id, i.partes) {
                panic!("{e}");
            }
            assert_ne!(i.nombre, i.id, "{}: falta [language] name", i.id);
            assert_eq!(Some(i.nombre.as_str()), i.texto("language.name"));
            assert!(
                i.texto("language.name").is_some(),
                "{}: falta [language] name",
                i.id
            );
        }
    }

    /// Las traducciones completas ([`COMPLETOS`]) tienen las mismas claves y marcadores que
    /// `en`. Las de la comunidad pueden estar a medias (lo que falte sale en inglés), pero sin
    /// claves de más ni marcadores distintos.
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
            if COMPLETOS.contains(&i.id) {
                let faltan: Vec<&str> = en.claves().filter(|k| i.texto(k).is_none()).collect();
                assert!(faltan.is_empty(), "{}: faltan {faltan:?}", i.id);
            }
        }
        for c in COMPLETOS {
            assert!(
                idiomas().iter().any(|i| i.id == c),
                "falta la carpeta locales/{c}"
            );
        }
    }

    #[test]
    fn elige_el_mas_parecido() {
        let id = |c: &str| idiomas()[mejor(c)].id;
        assert_eq!(id("es-419"), "es-419");
        assert_eq!(id("es-GT"), "es-419");
        assert_eq!(id("es_MX"), "es-419");
        assert_eq!(id("ES"), "es-419");
        // Extra: Puerto Rico (y su variante de Windows con guion bajo).
        assert_eq!(id("es-PR"), "es-419");
        assert_eq!(id("es_PR"), "es-419");
        assert_eq!(id("en-US"), "en");
        assert_eq!(id("ja-JP"), "ja");
        assert_eq!(id("de-AT"), "de");
        assert_eq!(id("fr-CA"), "fr");
        assert_eq!(id("pt-PT"), "pt-BR");
        assert_eq!(id("zh-Hans-CN"), "zh-CN");
        assert_eq!(id("ko-KR"), "ko");
        assert_eq!(id("pl-PL"), "pl");
        assert_eq!(id("fi-FI"), "en");
        assert_eq!(id(""), "en");
    }

    /// Extra: lo que piden Windows y Linux para los idiomas nuevos, con su escritura y sus
    /// códigos viejos.
    #[test]
    fn idiomas_del_sistema_con_otro_nombre() {
        let id = |c: &str| idiomas()[mejor(c)].id;
        // Chino: la escritura manda; sin ella, la región.
        assert_eq!(id("zh-TW"), "zh-TW");
        assert_eq!(id("zh-Hant"), "zh-TW");
        assert_eq!(id("zh-Hant-TW"), "zh-TW");
        assert_eq!(id("zh-HK"), "zh-TW");
        assert_eq!(id("zh_HK.UTF-8".split('.').next().unwrap()), "zh-TW");
        assert_eq!(id("zh-MO"), "zh-TW");
        assert_eq!(id("zh-Hans-HK"), "zh-CN");
        assert_eq!(id("zh-SG"), "zh-CN");
        assert_eq!(id("zh"), "zh-CN");
        // Códigos viejos o de ISO 639-3.
        assert_eq!(id("tl"), "fil");
        assert_eq!(id("tl-PH"), "fil");
        assert_eq!(id("fil-PH"), "fil");
        assert_eq!(id("jw"), "jv");
        assert_eq!(id("in-ID"), "id");
        assert_eq!(id("prs-AF"), "fa");
        assert_eq!(id("iw"), "he");
        assert_eq!(id("iw-IL"), "he");
        assert_eq!(id("mo"), "ro");
        assert_eq!(id("zsm"), "ms");
        // Con región o escritura: el idioma.
        assert_eq!(id("ar-SA"), "ar");
        assert_eq!(id("fa-IR"), "fa");
        assert_eq!(id("ur-PK"), "ur");
        assert_eq!(id("ha-Latn-NG"), "ha");
        assert_eq!(id("sw-KE"), "sw");
        assert_eq!(id("am-ET"), "am");
        assert_eq!(id("ta-LK"), "ta");
        assert_eq!(id("bn-BD"), "bn");
        assert_eq!(id("pa-IN"), "pa");
        assert_eq!(id("pa-Guru-IN"), "pa");
        assert_eq!(id("ru-RU"), "ru");
        assert_eq!(id("tr-TR"), "tr");
        assert_eq!(id("vi-VN"), "vi");
        assert_eq!(id("it-CH"), "it");
        assert_eq!(id("he-IL"), "he");
        assert_eq!(id("uk-UA"), "uk");
        assert_eq!(id("el-GR"), "el");
        assert_eq!(id("el-CY"), "el");
        assert_eq!(id("sv-SE"), "sv");
        assert_eq!(id("sv-FI"), "sv");
        assert_eq!(id("nl-NL"), "nl");
        assert_eq!(id("nl-BE"), "nl");
        assert_eq!(id("pl-PL"), "pl");
        assert_eq!(id("ms-MY"), "ms");
        assert_eq!(id("ms-Latn-BN"), "ms");
        assert_eq!(id("ro-RO"), "ro");
        assert_eq!(id("ro-MD"), "ro");
        assert_eq!(id("cs-CZ"), "cs");
        assert_eq!(id("hu-HU"), "hu");
        // El panyabí de Pakistán (alfabeto árabe) no es el de aquí (gurmukhi).
        assert_eq!(id("pa-Arab-PK"), "en");
        assert_eq!(id("pa-PK"), "en");
        assert_eq!(id("pa_PK"), "en");
    }

    #[test]
    fn derecha_a_izquierda() {
        for c in ["ar", "fa", "ur", "he", "fa-IR", "ar_EG", "he-IL"] {
            assert!(es_rtl(c), "{c}");
        }
        for c in ["en", "es-419", "ja", "hi", "ta", "zh-TW", "am", ""] {
            assert!(!es_rtl(c), "{c}");
        }
        let rtl: Vec<&str> = idiomas().iter().filter(|i| i.rtl()).map(|i| i.id).collect();
        assert_eq!(rtl, ["ar", "fa", "he", "ur"]);
        // Empieza con algo latino o un marcador: RLM delante. En árabe desde el principio, o
        // sin letras árabes: igual.
        let rlm = |s: &str| format!("{RLM}{s}");
        assert_eq!(con_direccion_rtl("{name} متصل"), Some(rlm("{name} متصل")));
        assert_eq!(con_direccion_rtl("Axolot موجود"), Some(rlm("Axolot موجود")));
        assert_eq!(con_direccion_rtl("3 ثوانٍ"), None);
        assert_eq!(con_direccion_rtl("متصل بـ PS5"), None);
        assert_eq!(con_direccion_rtl("Steam"), None);
        assert_eq!(con_direccion_rtl("Steam לא מותקן"), Some(rlm("Steam לא מותקן")));
        assert_eq!(con_direccion_rtl("{n} fps"), None);
        assert_eq!(con_direccion_rtl(&rlm("F7 للإيقاف")), None);
        // Cada línea por su cuenta.
        assert_eq!(
            con_direccion_rtl("وحدة التحكم\nSelect + RB أو Tab"),
            Some(format!("وحدة التحكم\n{RLM}Select + RB أو Tab"))
        );
        // Así quedan al cargarlos: ninguna línea árabe empieza de izquierda a derecha.
        for i in idiomas().iter().filter(|i| i.rtl()) {
            for k in i.claves() {
                assert_eq!(con_direccion_rtl(i.texto(k).unwrap()), None, "{}: {k}", i.id);
            }
        }
    }

    /// Extra: los borradores (traducción automática) tienen casi todas las claves de `en`; lo
    /// que falte sale en inglés. Ver `locales-borrador/REVISION.md`.
    #[test]
    fn los_borradores_estan_casi_completos() {
        let en = base();
        let total = en.claves().count();
        let borradores: Vec<&Idioma> = idiomas().iter().filter(|i| i.borrador).collect();
        assert!(borradores.len() >= 33, "{}", borradores.len());
        for i in borradores {
            assert!(!COMPLETOS.contains(&i.id), "{} es borrador y completo", i.id);
            let faltan: Vec<&str> = en.claves().filter(|k| i.texto(k).is_none()).collect();
            let cobertura = 1.0 - faltan.len() as f64 / total as f64;
            assert!(
                cobertura >= COBERTURA_MINIMA_BORRADOR,
                "{}: solo {:.1} % de las claves; faltan {faltan:?}",
                i.id,
                cobertura * 100.0
            );
        }
        for c in COMPLETOS {
            assert!(idiomas().iter().any(|i| i.id == c && !i.borrador), "{c}");
        }
    }

    /// Extra: «Automático» con el idioma de pantalla y el formato regional de Windows.
    #[test]
    fn automatico_mira_pantalla_y_formato_regional() {
        let id = |p: Option<&str>, r: Option<&str>| idiomas()[elegir_auto(p, r)].id;
        // Windows en inglés con formato regional de Puerto Rico: español.
        assert_eq!(id(Some("en-US"), Some("es-PR")), "es-419");
        // Windows en español: español, sea cual sea el formato.
        assert_eq!(id(Some("es-PR"), Some("en-US")), "es-419");
        assert_eq!(id(Some("es-MX"), None), "es-419");
        // Todo en inglés: inglés.
        assert_eq!(id(Some("en-US"), Some("en-PR")), "en");
        // Windows en otro idioma traducido: ese.
        assert_eq!(id(Some("de-DE"), Some("es-AR")), "de");
        assert_eq!(id(Some("ja-JP"), Some("ja-JP")), "ja");
        // Un idioma sin traducción: el del formato regional, y si no, inglés.
        assert_eq!(id(Some("fi-FI"), Some("es-AR")), "es-419");
        assert_eq!(id(Some("fi-FI"), Some("fi-FI")), "en");
        // Extra: los idiomas nuevos, también desde el formato regional.
        assert_eq!(id(Some("ko-KR"), Some("ko-KR")), "ko");
        assert_eq!(id(Some("en-US"), Some("zh-HK")), "zh-TW");
        assert_eq!(id(Some("pa-Arab-PK"), Some("ur-PK")), "ur");
        assert_eq!(id(None, None), "en");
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

    /// Claves literales de cada `t!("…")` de un archivo, sin contar las líneas de comentario.
    fn claves_t(texto: &str) -> Vec<String> {
        let codigo: Vec<&str> = texto
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect();
        let codigo = codigo.join("\n");
        // Partido en dos para que esta línea no cuente como un uso.
        let aguja = concat!("t", "!(");
        let mut v = Vec::new();
        let mut resto = codigo.as_str();
        while let Some(i) = resto.find(aguja) {
            let antes = resto[..i].chars().next_back();
            resto = &resto[i + aguja.len()..];
            // `print!(`, `assert!(`…: no son el nuestro.
            if antes.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let Some(lit) = resto.trim_start().strip_prefix('"') else {
                continue;
            };
            if let Some(fin) = lit.find('"') {
                v.push(lit[..fin].to_owned());
            }
        }
        v
    }

    #[test]
    fn extrae_las_claves_de_t() {
        let src = concat!(
            "let a = t",
            "!(\"a.b\");\n",
            "    // t",
            "!(\"comentario\")\n",
            "print",
            "!(\"x\"); chiaki_i18n::t",
            "!(\n    \"c.d\", n = 1);\n",
            "t",
            "!(clave_variable)",
        );
        assert_eq!(claves_t(src), ["a.b", "c.d"]);
    }

    /// Ninguna clave usada en el código queda sin texto: recorre los `.rs` del workspace
    /// (menos `target/`, `notas-locales/` y carpetas ocultas) y busca cada `t!("…")` en `locales/en/`.
    #[test]
    fn las_claves_del_codigo_existen_en_ingles() {
        let raiz = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut pendientes = vec![raiz];
        let (mut usadas, mut faltan) = (0usize, Vec::new());
        while let Some(dir) = pendientes.pop() {
            let Ok(entradas) = std::fs::read_dir(&dir) else {
                continue;
            };
            for e in entradas.flatten() {
                let ruta = e.path();
                let nombre = e.file_name().to_string_lossy().into_owned();
                if ruta.is_dir() {
                    // `notas-locales/` son notas y borradores sueltos fuera de git (en la PC de
                    // Josue), no código de la app.
                    if !nombre.starts_with('.') && nombre != "target" && nombre != "notas-locales" {
                        pendientes.push(ruta);
                    }
                } else if nombre.ends_with(".rs") {
                    let Ok(texto) = std::fs::read_to_string(&ruta) else {
                        continue;
                    };
                    for clave in claves_t(&texto) {
                        usadas += 1;
                        if base().texto(&clave).is_none() {
                            faltan.push(format!("{}: {clave}", ruta.display()));
                        }
                    }
                }
            }
        }
        assert!(usadas > 0, "no se encontró ningún t!(…) en el workspace");
        assert!(
            faltan.is_empty(),
            "claves usadas en el código que no están en locales/en/: {faltan:#?}"
        );
    }
}
