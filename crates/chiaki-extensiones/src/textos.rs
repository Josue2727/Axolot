//! Las traducciones de una extensión: `locales/<idioma>.toml` dentro del paquete. Solo cubren
//! los textos de la propia extensión (su nombre, su descripción y los nombres de sus temas y
//! fondos); nunca pasan por `chiaki_i18n`, así que no pueden cambiar ningún texto de la app.
//!
//! ```toml
//! nombre = "Sunrise lake"
//! descripcion = "A theme and a background."
//!
//! [temas]
//! lago_amanecer = "Sunrise lake"
//!
//! [fondos]
//! lago = "Lake at sunrise"
//!
//! # Los ajustes de una extensión con código: el nombre, su descripción y sus opciones.
//! [ajustes]
//! avisar = "Notify"
//! "avisar.descripcion" = "Every few clips."
//! "idioma.es" = "Spanish"
//!
//! # Sus comandos del menú del stream y sus widgets del HUD (con la unidad de un número).
//! [comandos]
//! reiniciar = "Count from zero"
//!
//! [widgets]
//! clips = "Clips"
//! "meta.unidad" = "clips"
//! ```

use std::collections::BTreeMap;
use std::fmt;

use chiaki_settings::temas::comunidad;

use crate::manifiesto::{tabla_toml, texto, MAX_DESCRIPCION, MAX_NOMBRE, MAX_NOMBRE_WIDGET};

/// Cuántos idiomas puede traer una extensión.
pub const MAX_IDIOMAS: usize = 40;
/// Largo máximo del código de idioma (`es-419`, `pt-BR`, `zh-Hans-CN`…).
pub const MAX_CODIGO: usize = 16;

/// Los textos de un idioma.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Idioma {
    pub nombre: Option<String>,
    pub descripcion: Option<String>,
    /// Id del tema dentro de la extensión → nombre.
    pub temas: BTreeMap<String, String>,
    /// Id del fondo → nombre.
    pub fondos: BTreeMap<String, String>,
    /// Clave de un ajuste → nombre; `<clave>.descripcion` → su descripción; `<clave>.<opción>`
    /// → el nombre de una opción.
    pub ajustes: BTreeMap<String, String>,
    /// Id de un comando del menú del stream → su nombre.
    pub comandos: BTreeMap<String, String>,
    /// Id de un widget del HUD → su nombre; `<id>.unidad` → su unidad.
    pub widgets: BTreeMap<String, String>,
}

/// Por qué un archivo de idioma no vale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorTextos {
    /// El nombre del archivo no es un código de idioma.
    Codigo(String),
    Toml { linea: Option<usize>, detalle: String },
    /// Una clave no es texto o es muy larga.
    Valor(String),
}

impl fmt::Display for ErrorTextos {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ErrorTextos::Codigo(c) => write!(f, "`{c}` is not a language code (like es-419)"),
            ErrorTextos::Toml { linea: Some(n), detalle } => {
                write!(f, "invalid TOML at line {n}: {detalle}")
            }
            ErrorTextos::Toml { linea: None, detalle } => write!(f, "invalid TOML: {detalle}"),
            ErrorTextos::Valor(k) => write!(f, "`{k}` is not text or is too long"),
        }
    }
}

/// `es`, `es-419`, `pt-BR`, `zh-Hans-CN`: 2 o 3 letras y hasta dos partes más.
pub fn codigo_valido(c: &str) -> bool {
    let mut partes = c.split('-');
    let primera = partes.next().unwrap_or("");
    c.len() <= MAX_CODIGO
        && (2..=3).contains(&primera.len())
        && primera.bytes().all(|b| b.is_ascii_lowercase())
        && partes.clone().count() <= 2
        && partes.all(|p| (2..=8).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// Lee un `locales/<codigo>.toml`. Las claves desconocidas se ignoran.
pub fn leer(texto_toml: &str) -> Result<Idioma, ErrorTextos> {
    let t = tabla_toml(texto_toml).map_err(|(linea, detalle)| ErrorTextos::Toml { linea, detalle })?;
    let opcional = |clave: &str, max: usize| -> Result<Option<String>, ErrorTextos> {
        match t.get(clave) {
            None => Ok(None),
            v => texto(v, max)
                .map(|s| (!s.is_empty()).then_some(s))
                .ok_or_else(|| ErrorTextos::Valor(clave.to_owned())),
        }
    };
    let mapa = |clave: &str, max: usize| -> Result<BTreeMap<String, String>, ErrorTextos> {
        let mut m = BTreeMap::new();
        match t.get(clave) {
            None => {}
            Some(toml::Value::Table(tabla)) => {
                for (id, v) in tabla {
                    let s = texto(Some(v), max)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| ErrorTextos::Valor(format!("{clave}.{id}")))?;
                    m.insert(id.clone(), s);
                }
            }
            Some(_) => return Err(ErrorTextos::Valor(clave.to_owned())),
        }
        Ok(m)
    };
    Ok(Idioma {
        nombre: opcional("nombre", MAX_NOMBRE)?,
        descripcion: opcional("descripcion", MAX_DESCRIPCION)?,
        temas: mapa("temas", comunidad::MAX_TEXTO)?,
        fondos: mapa("fondos", comunidad::MAX_TEXTO)?,
        ajustes: mapa("ajustes", MAX_DESCRIPCION)?,
        comandos: mapa("comandos", comunidad::MAX_TEXTO)?,
        widgets: mapa("widgets", MAX_NOMBRE_WIDGET)?,
    })
}

/// Los idiomas de una extensión, por código.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Textos {
    pub idiomas: BTreeMap<String, Idioma>,
}

impl Textos {
    /// El mejor idioma para `idioma` (el de la app): el mismo código, otro de la misma lengua
    /// (`es-MX` → `es-419`), el inglés, o ninguno.
    fn elegir(&self, idioma: &str) -> impl Iterator<Item = &Idioma> {
        let lengua = idioma.split('-').next().unwrap_or("");
        let exacto = self
            .idiomas
            .iter()
            .find(|(c, _)| c.eq_ignore_ascii_case(idioma))
            .map(|(_, i)| i);
        let misma_lengua = self
            .idiomas
            .iter()
            .find(|(c, _)| {
                !lengua.is_empty()
                    && c.split('-').next().is_some_and(|l| l.eq_ignore_ascii_case(lengua))
            })
            .map(|(_, i)| i);
        let ingles = self.idiomas.get("en");
        exacto.into_iter().chain(misma_lengua).chain(ingles)
    }

    pub fn nombre(&self, idioma: &str) -> Option<&str> {
        self.elegir(idioma).find_map(|i| i.nombre.as_deref())
    }

    pub fn descripcion(&self, idioma: &str) -> Option<&str> {
        self.elegir(idioma).find_map(|i| i.descripcion.as_deref())
    }

    pub fn tema(&self, id: &str, idioma: &str) -> Option<&str> {
        self.elegir(idioma).find_map(|i| i.temas.get(id).map(String::as_str))
    }

    pub fn fondo(&self, id: &str, idioma: &str) -> Option<&str> {
        self.elegir(idioma).find_map(|i| i.fondos.get(id).map(String::as_str))
    }

    /// El texto `clave` de los ajustes (`avisar`, `avisar.descripcion`, `idioma.es`…).
    pub fn ajuste(&self, clave: &str, idioma: &str) -> Option<&str> {
        self.elegir(idioma).find_map(|i| i.ajustes.get(clave).map(String::as_str))
    }

    /// El nombre del comando `id`.
    pub fn comando(&self, id: &str, idioma: &str) -> Option<&str> {
        self.elegir(idioma).find_map(|i| i.comandos.get(id).map(String::as_str))
    }

    /// El texto `clave` de los widgets (`clips` o `clips.unidad`). La unidad no puede ser más
    /// larga que la del manifiesto.
    pub fn widget(&self, clave: &str, idioma: &str) -> Option<&str> {
        let max = if clave.ends_with(".unidad") {
            crate::manifiesto::MAX_UNIDAD
        } else {
            MAX_NOMBRE_WIDGET
        };
        self.elegir(idioma)
            .find_map(|i| i.widgets.get(clave).map(String::as_str))
            .filter(|t| t.chars().count() <= max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codigos() {
        for bien in ["en", "es", "es-419", "pt-BR", "zh-CN", "zh-Hans-CN", "fil"] {
            assert!(codigo_valido(bien), "{bien}");
        }
        for mal in ["", "e", "EN", "español", "es_MX", "es-", "../en", "en.toml", "a-b-c-d", "es-4"] {
            assert!(!codigo_valido(mal), "{mal}");
        }
    }

    #[test]
    fn lee_y_elige_el_idioma() {
        let en = leer("nombre = \"Lake\"\n[temas]\nlago = \"Lake\"\n[fondos]\nf = \"Dawn\"\n").unwrap();
        let es = leer("nombre = \"Lago\"\ndescripcion = \"Un tema\"\n[temas]\nlago = \"Lago\"\n").unwrap();
        let t = Textos {
            idiomas: [("en".to_owned(), en), ("es-419".to_owned(), es)].into(),
        };
        assert_eq!(t.nombre("es-419"), Some("Lago"));
        assert_eq!(t.nombre("es-MX"), Some("Lago"));
        assert_eq!(t.nombre("de"), Some("Lake"));
        assert_eq!(t.descripcion("de"), None);
        assert_eq!(t.descripcion("es"), Some("Un tema"));
        // Lo que falta en español sale en inglés.
        assert_eq!(t.fondo("f", "es-419"), Some("Dawn"));
        assert_eq!(t.tema("otro", "es-419"), None);
    }

    #[test]
    fn comandos_y_widgets() {
        let en = leer(
            "[comandos]\nmarcar = \"Mark\"\n[widgets]\nmarcas = \"Marks\"\n\"meta.unidad\" = \"clips\"\n\"otra.unidad\" = \"much too long\"\n",
        )
        .unwrap();
        let t = Textos { idiomas: [("en".to_owned(), en)].into() };
        assert_eq!(t.comando("marcar", "de"), Some("Mark"));
        assert_eq!(t.widget("marcas", "de"), Some("Marks"));
        assert_eq!(t.widget("meta.unidad", "de"), Some("clips"));
        // Una unidad más larga que lo que cabe se ignora (queda la del manifiesto).
        assert_eq!(t.widget("otra.unidad", "de"), None);
        // Un nombre de widget más largo de lo que cabe: el archivo no vale.
        assert_eq!(
            leer(&format!("[widgets]\nx = \"{}\"", "a".repeat(25))).unwrap_err(),
            ErrorTextos::Valor("widgets.x".into())
        );
    }

    #[test]
    fn rechaza_valores_que_no_son_texto() {
        assert_eq!(leer("nombre = 3").unwrap_err(), ErrorTextos::Valor("nombre".into()));
        assert_eq!(
            leer(&format!("[temas]\nx = \"{}\"", "a".repeat(41))).unwrap_err(),
            ErrorTextos::Valor("temas.x".into())
        );
        assert_eq!(leer("temas = \"x\"").unwrap_err(), ErrorTextos::Valor("temas".into()));
        assert!(matches!(leer("nombre = ").unwrap_err(), ErrorTextos::Toml { .. }));
        // Una clave de la app (o cualquier otra) se ignora: solo se leen las de la extensión.
        let i = leer("\"settings.title\" = \"X\"\n[settings]\ntitle = \"X\"\n").unwrap();
        assert_eq!(i, Idioma::default());
    }
}
