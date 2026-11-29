//! El manifiesto de una extensión (`extension.toml`, ver [`crate::marca::MANIFIESTO`]): quién
//! es, qué versión, qué pide y qué trae. El formato está en `docs/EXTENSIONES-GUIA.md`.
//!
//! Las claves desconocidas se ignoran (como en los temas), así que un manifiesto de una versión
//! más nueva se puede leer igual: lo que esta versión no sabe hacer queda en
//! [`Incompatible`].

use std::fmt;

use chiaki_settings::temas::comunidad;

/// Versión del formato de paquete que lee esta versión de Axolot.
pub const FORMATO: i64 = 1;
/// Versión de la app, para `app = ">=1.1"` (la del workspace).
pub const VERSION_APP: &str = env!("CARGO_PKG_VERSION");

/// Largo del id de una extensión (solo ASCII).
pub const MAX_ID: usize = 40;
/// Largo del nombre, el autor y la licencia, en caracteres.
pub const MAX_NOMBRE: usize = 60;
/// Largo de la descripción, en caracteres.
pub const MAX_DESCRIPCION: usize = 300;
/// Largo de la URL de la fuente.
pub const MAX_FUENTE: usize = 200;
/// Cuántos fondos sueltos puede traer.
pub const MAX_FONDOS: usize = 20;

/// Lo que una extensión puede pedir (las que esta versión sabe dar). Las demás capacidades del
/// diseño (`eventos.sesion`, `red`…) necesitan código y llegan en la fase 2 en adelante.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Capacidad {
    /// Temas de color (`temas/*.toml`).
    Temas,
    /// Fondos de Inicio (`[[fondos]]`).
    Fondos,
}

impl Capacidad {
    pub const TODAS: [Capacidad; 2] = [Capacidad::Temas, Capacidad::Fondos];

    pub fn id(self) -> &'static str {
        match self {
            Capacidad::Temas => "temas",
            Capacidad::Fondos => "fondos",
        }
    }

    pub fn de(id: &str) -> Option<Capacidad> {
        Self::TODAS.into_iter().find(|c| c.id() == id)
    }
}

/// Un fondo suelto que declara el manifiesto.
#[derive(Debug, Clone, PartialEq)]
pub struct FondoDeclarado {
    /// Id dentro de la extensión (como el de un tema).
    pub id: String,
    pub nombre: String,
    /// Ruta dentro del paquete: `fondos/<archivo>.png|jpg|jpeg`.
    pub archivo: String,
    /// Opacidad sobre el color de fondo del tema (de 0,2 a 1; 0,6 si falta).
    pub opacidad: f32,
}

/// Un manifiesto válido.
#[derive(Debug, Clone, PartialEq)]
pub struct Manifiesto {
    pub formato: i64,
    pub id: String,
    pub nombre: String,
    pub version: semver::Version,
    pub autor: String,
    pub licencia: String,
    /// Puede quedar vacía.
    pub descripcion: String,
    /// URL `https://` del código o los archivos fuente.
    pub fuente: Option<String>,
    /// Qué versiones de la app sirven (`app = ">=1.1"`), tal como viene.
    pub app: Option<String>,
    /// Las capacidades que pide y esta versión conoce, sin repetir y en orden.
    pub capacidades: Vec<Capacidad>,
    /// Las que pide y esta versión no conoce (la hacen incompatible).
    pub capacidades_desconocidas: Vec<String>,
    /// Trae `mundo = "…"`: lleva código (fase 2).
    pub con_codigo: bool,
    pub fondos: Vec<FondoDeclarado>,
}

/// Por qué un manifiesto no vale. El texto (`Display`) es para el registro, en inglés.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorManifiesto {
    /// TOML mal escrito; `linea` empieza en 1.
    Toml { linea: Option<usize>, detalle: String },
    /// Falta un campo obligatorio.
    Falta(&'static str),
    /// Un campo no tiene un valor válido.
    Invalido(&'static str),
    /// Dos fondos con el mismo id.
    FondoRepetido(String),
    /// Más de [`MAX_FONDOS`] fondos.
    DemasiadosFondos,
}

impl fmt::Display for ErrorManifiesto {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ErrorManifiesto::Toml { linea: Some(n), detalle } => {
                write!(f, "invalid TOML at line {n}: {detalle}")
            }
            ErrorManifiesto::Toml { linea: None, detalle } => write!(f, "invalid TOML: {detalle}"),
            ErrorManifiesto::Falta(c) => write!(f, "missing `{c}`"),
            ErrorManifiesto::Invalido(c) => write!(f, "invalid `{c}`"),
            ErrorManifiesto::FondoRepetido(id) => write!(f, "two backgrounds with id `{id}`"),
            ErrorManifiesto::DemasiadosFondos => {
                write!(f, "more than {MAX_FONDOS} backgrounds")
            }
        }
    }
}

/// Lo que esta versión no puede usar de una extensión válida.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Incompatible {
    /// `formato` de una versión más nueva.
    FormatoNuevo(i64),
    /// `app` no incluye esta versión.
    VersionApp(String),
    /// Una capacidad que esta versión no conoce.
    Capacidad(String),
    /// Lleva código (Wasm): llega en la fase 2.
    Codigo,
}

impl fmt::Display for Incompatible {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Incompatible::FormatoNuevo(n) => {
                write!(f, "package format {n} needs a newer app (this one reads {FORMATO})")
            }
            Incompatible::VersionApp(r) => {
                write!(f, "needs app version {r} (this is {VERSION_APP})")
            }
            Incompatible::Capacidad(c) => write!(f, "capability `{c}` is not supported"),
            Incompatible::Codigo => write!(f, "contains code, which this version can't run"),
        }
    }
}

/// Id de una extensión: minúsculas, números, `_` y `-`, de 2 a [`MAX_ID`], empezando por letra
/// o número. Es el nombre de su carpeta, así que tampoco puede ser un nombre reservado de
/// Windows (`con`, `nul`, `com1`…).
pub fn id_valido(s: &str) -> bool {
    !crate::paquete::reservado_windows(s)
        && (2..=MAX_ID).contains(&s.len())
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// Id de un tema o un fondo dentro de la extensión (las mismas reglas que un tema de la
/// comunidad).
pub fn id_local_valido(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= comunidad::MAX_ID
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// Texto sin espacios a los lados, con los caracteres de control cambiados por espacios, de
/// hasta `max` caracteres.
pub(crate) fn texto(v: Option<&toml::Value>, max: usize) -> Option<String> {
    let s: String = v?
        .as_str()?
        .trim()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    (s.chars().count() <= max).then_some(s)
}

/// Lee TOML y da el número de línea si está mal escrito.
pub(crate) fn tabla_toml(texto: &str) -> Result<toml::Table, (Option<usize>, String)> {
    let texto = texto.strip_prefix('\u{feff}').unwrap_or(texto);
    toml::from_str(texto).map_err(|e: toml::de::Error| {
        let linea = e.span().map(|s| {
            texto.as_bytes()[..s.start.min(texto.len())]
                .iter()
                .filter(|&&b| b == b'\n')
                .count()
                + 1
        });
        (linea, e.message().to_owned())
    })
}

/// Lee el texto de un `extension.toml`.
pub fn leer(texto_toml: &str) -> Result<Manifiesto, ErrorManifiesto> {
    use toml::Value;
    let t = tabla_toml(texto_toml)
        .map_err(|(linea, detalle)| ErrorManifiesto::Toml { linea, detalle })?;
    let formato = match t.get("formato") {
        Some(Value::Integer(n)) if *n >= 1 => *n,
        None => return Err(ErrorManifiesto::Falta("formato")),
        _ => return Err(ErrorManifiesto::Invalido("formato")),
    };
    let obligatorio = |clave: &'static str, max: usize| -> Result<String, ErrorManifiesto> {
        match t.get(clave) {
            None => Err(ErrorManifiesto::Falta(clave)),
            v => texto(v, max)
                .filter(|s| !s.is_empty())
                .ok_or(ErrorManifiesto::Invalido(clave)),
        }
    };
    let id = match t.get("id") {
        None => return Err(ErrorManifiesto::Falta("id")),
        Some(Value::String(s)) if id_valido(s) => s.clone(),
        _ => return Err(ErrorManifiesto::Invalido("id")),
    };
    let nombre = obligatorio("nombre", MAX_NOMBRE)?;
    let version = match t.get("version") {
        None => return Err(ErrorManifiesto::Falta("version")),
        Some(Value::String(s)) => semver::Version::parse(s.trim())
            .map_err(|_| ErrorManifiesto::Invalido("version"))?,
        _ => return Err(ErrorManifiesto::Invalido("version")),
    };
    let autor = obligatorio("autor", MAX_NOMBRE)?;
    let licencia = obligatorio("licencia", MAX_NOMBRE)?;
    let descripcion = match t.get("descripcion") {
        None => String::new(),
        v => texto(v, MAX_DESCRIPCION).ok_or(ErrorManifiesto::Invalido("descripcion"))?,
    };
    let fuente = match t.get("fuente") {
        None => None,
        v => {
            let s = texto(v, MAX_FUENTE).ok_or(ErrorManifiesto::Invalido("fuente"))?;
            let valida = s.starts_with("https://")
                && s.len() > "https://".len()
                && !s.chars().any(char::is_whitespace);
            if !valida {
                return Err(ErrorManifiesto::Invalido("fuente"));
            }
            Some(s)
        }
    };
    let app = match t.get("app") {
        None => None,
        Some(Value::String(s)) => {
            semver::VersionReq::parse(s.trim()).map_err(|_| ErrorManifiesto::Invalido("app"))?;
            Some(s.trim().to_owned())
        }
        _ => return Err(ErrorManifiesto::Invalido("app")),
    };
    let mut capacidades = Vec::new();
    let mut capacidades_desconocidas = Vec::new();
    match t.get("capacidades") {
        None => return Err(ErrorManifiesto::Falta("capacidades")),
        Some(Value::Array(lista)) => {
            for v in lista {
                let nombre = v
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && s.len() <= 64)
                    .ok_or(ErrorManifiesto::Invalido("capacidades"))?;
                match Capacidad::de(nombre) {
                    Some(c) if !capacidades.contains(&c) => capacidades.push(c),
                    Some(_) => {}
                    None if !capacidades_desconocidas.iter().any(|d| d == nombre) => {
                        capacidades_desconocidas.push(nombre.to_owned())
                    }
                    None => {}
                }
            }
        }
        _ => return Err(ErrorManifiesto::Invalido("capacidades")),
    }
    capacidades.sort();
    let con_codigo = t.contains_key("mundo");
    let fondos = match t.get("fondos") {
        None => Vec::new(),
        Some(Value::Array(lista)) => {
            if lista.len() > MAX_FONDOS {
                return Err(ErrorManifiesto::DemasiadosFondos);
            }
            let mut fondos: Vec<FondoDeclarado> = Vec::new();
            for v in lista {
                let f = fondo(v)?;
                if fondos.iter().any(|g| g.id == f.id) {
                    return Err(ErrorManifiesto::FondoRepetido(f.id));
                }
                fondos.push(f);
            }
            fondos
        }
        _ => return Err(ErrorManifiesto::Invalido("fondos")),
    };
    Ok(Manifiesto {
        formato,
        id,
        nombre,
        version,
        autor,
        licencia,
        descripcion,
        fuente,
        app,
        capacidades,
        capacidades_desconocidas,
        con_codigo,
        fondos,
    })
}

fn fondo(v: &toml::Value) -> Result<FondoDeclarado, ErrorManifiesto> {
    let t = v.as_table().ok_or(ErrorManifiesto::Invalido("fondos"))?;
    let id = t
        .get("id")
        .and_then(toml::Value::as_str)
        .filter(|s| id_local_valido(s))
        .ok_or(ErrorManifiesto::Invalido("fondos.id"))?
        .to_owned();
    let nombre = texto(t.get("nombre"), comunidad::MAX_TEXTO)
        .filter(|s| !s.is_empty())
        .ok_or(ErrorManifiesto::Invalido("fondos.nombre"))?;
    // `fondos/<nombre>.<png|jpg|jpeg>`: la comprobación completa de la ruta la hace el paquete.
    let archivo = t
        .get("archivo")
        .and_then(toml::Value::as_str)
        .map(|s| s.trim().replace('\\', "/"))
        .filter(|s| {
            s.strip_prefix("fondos/").is_some_and(|resto| {
                !resto.is_empty()
                    && !resto.contains('/')
                    && matches!(
                        resto.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).as_deref(),
                        Some("png" | "jpg" | "jpeg")
                    )
            })
        })
        .ok_or(ErrorManifiesto::Invalido("fondos.archivo"))?;
    let opacidad = match t.get("opacidad") {
        None => 0.6,
        Some(v) => {
            let o = v
                .as_float()
                .or_else(|| v.as_integer().map(|i| i as f64))
                .ok_or(ErrorManifiesto::Invalido("fondos.opacidad"))?;
            if !(0.2..=1.0).contains(&o) {
                return Err(ErrorManifiesto::Invalido("fondos.opacidad"));
            }
            o as f32
        }
    };
    Ok(FondoDeclarado { id, nombre, archivo, opacidad })
}

impl Manifiesto {
    /// ¿Qué no puede usar esta versión? (`None`: nada, es compatible).
    pub fn incompatible(&self) -> Option<Incompatible> {
        if self.formato > FORMATO {
            return Some(Incompatible::FormatoNuevo(self.formato));
        }
        if self.con_codigo {
            return Some(Incompatible::Codigo);
        }
        if let Some(c) = self.capacidades_desconocidas.first() {
            return Some(Incompatible::Capacidad(c.clone()));
        }
        if let Some(req) = &self.app {
            let cumple = match (semver::VersionReq::parse(req), semver::Version::parse(VERSION_APP)) {
                (Ok(r), Ok(v)) => r.matches(&v),
                _ => false,
            };
            if !cumple {
                return Some(Incompatible::VersionApp(req.clone()));
            }
        }
        None
    }

    pub fn pide(&self, c: Capacidad) -> bool {
        self.capacidades.contains(&c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) const MINIMO: &str = r#"
formato = 1
id = "lago"
nombre = "Lago al amanecer"
version = "1.0.0"
autor = "Alguien"
licencia = "CC0-1.0"
capacidades = ["temas", "fondos"]

[[fondos]]
id = "lago"
nombre = "Lago"
archivo = "fondos/lago.png"
"#;

    #[test]
    fn lee_el_minimo() {
        let m = leer(MINIMO).unwrap();
        assert_eq!((m.id.as_str(), m.nombre.as_str()), ("lago", "Lago al amanecer"));
        assert_eq!(m.version, semver::Version::new(1, 0, 0));
        assert_eq!(m.capacidades, [Capacidad::Temas, Capacidad::Fondos]);
        assert_eq!(m.fondos.len(), 1);
        assert!((m.fondos[0].opacidad - 0.6).abs() < 1e-6);
        assert_eq!(m.descripcion, "");
        assert!(m.incompatible().is_none());
        // Claves desconocidas y BOM: se ignoran.
        let m = leer(&format!("\u{feff}futuro = 3\n{MINIMO}\n[otra]\nx = 1\n")).unwrap();
        assert_eq!(m.id, "lago");
    }

    #[test]
    fn errores_claros() {
        let caso = |t: String| leer(&t).unwrap_err();
        assert_eq!(caso(MINIMO.replace("formato = 1\n", "")), ErrorManifiesto::Falta("formato"));
        assert_eq!(
            caso(MINIMO.replace("formato = 1", "formato = \"1\"")),
            ErrorManifiesto::Invalido("formato")
        );
        assert_eq!(caso(MINIMO.replace("id = \"lago\"\nnombre", "nombre")), ErrorManifiesto::Falta("id"));
        for id in ["", "a", "con", "com1", "Mayus", "con espacio", "-x", "ñu", &"x".repeat(41), "a/b", "..", "a:b"] {
            let t = MINIMO.replacen("id = \"lago\"", &format!("id = \"{id}\""), 1);
            assert_eq!(caso(t), ErrorManifiesto::Invalido("id"), "{id}");
        }
        assert_eq!(
            caso(MINIMO.replace("version = \"1.0.0\"", "version = \"1.0\"")),
            ErrorManifiesto::Invalido("version")
        );
        assert_eq!(caso(MINIMO.replace("autor = \"Alguien\"", "autor = \"  \"")), ErrorManifiesto::Invalido("autor"));
        assert_eq!(caso(MINIMO.replace("licencia = \"CC0-1.0\"\n", "")), ErrorManifiesto::Falta("licencia"));
        assert_eq!(caso(MINIMO.replace("capacidades = [\"temas\", \"fondos\"]", "")), ErrorManifiesto::Falta("capacidades"));
        assert_eq!(
            caso(format!("fuente = \"http://inseguro.example\"\n{MINIMO}")),
            ErrorManifiesto::Invalido("fuente")
        );
        assert_eq!(caso(format!("app = \"no es versión\"\n{MINIMO}")), ErrorManifiesto::Invalido("app"));
        assert_eq!(
            caso(MINIMO.replace("fondos/lago.png", "../lago.png")),
            ErrorManifiesto::Invalido("fondos.archivo")
        );
        assert_eq!(
            caso(MINIMO.replace("fondos/lago.png", "fondos/lago.gif")),
            ErrorManifiesto::Invalido("fondos.archivo")
        );
        assert_eq!(
            caso(format!("{MINIMO}\n[[fondos]]\nid = \"lago\"\nnombre = \"Otro\"\narchivo = \"fondos/b.png\"\n")),
            ErrorManifiesto::FondoRepetido("lago".into())
        );
        let ErrorManifiesto::Toml { linea, .. } = caso("formato = 1\nid = \n".into()) else {
            panic!("debía ser TOML mal escrito");
        };
        assert_eq!(linea, Some(2));
    }

    #[test]
    fn lo_que_esta_version_no_puede_usar() {
        let m = leer(&MINIMO.replace("formato = 1", "formato = 2")).unwrap();
        assert_eq!(m.incompatible(), Some(Incompatible::FormatoNuevo(2)));
        let m = leer(&format!("mundo = \"x:y@0.1.0\"\n{MINIMO}")).unwrap();
        assert_eq!(m.incompatible(), Some(Incompatible::Codigo));
        let m = leer(&MINIMO.replace("[\"temas\", \"fondos\"]", "[\"temas\", \"red\"]")).unwrap();
        assert_eq!(m.incompatible(), Some(Incompatible::Capacidad("red".into())));
        let m = leer(&format!("app = \">=99\"\n{MINIMO}")).unwrap();
        assert_eq!(m.incompatible(), Some(Incompatible::VersionApp(">=99".into())));
        let m = leer(&format!("app = \">=1.0, <99\"\n{MINIMO}")).unwrap();
        assert!(m.incompatible().is_none());
    }
}
