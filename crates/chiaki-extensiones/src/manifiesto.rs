//! El manifiesto de una extensión (`extension.toml`, ver [`crate::marca::MANIFIESTO`]): quién
//! es, qué versión, qué pide y qué trae. El formato está en `docs/EXTENSIONES-GUIA.md`.
//!
//! Las claves desconocidas se ignoran (como en los temas), así que un manifiesto de una versión
//! más nueva se puede leer igual: lo que esta versión no sabe hacer queda en
//! [`Incompatible`].

use std::fmt;

use chiaki_settings::temas::comunidad;

use crate::codigo::VersionMundo;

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
/// Cuántos ajustes puede declarar.
pub const MAX_AJUSTES: usize = 20;
/// Cuántas opciones puede tener un ajuste de tipo `lista`.
pub const MAX_OPCIONES: usize = 20;
/// Largo máximo de un ajuste de tipo `texto`.
pub const MAX_TEXTO_AJUSTE: usize = 200;
/// Largo de la clave de un ajuste (y de una clave del almacén).
pub const MAX_CLAVE: usize = 64;
/// Cuántos comandos del menú del stream puede declarar (`[[comandos]]`).
pub const MAX_COMANDOS: usize = 8;
/// Cuántos widgets del HUD puede declarar (`[[widgets]]`).
pub const MAX_WIDGETS: usize = 4;
/// Largo del nombre de un widget (lo que se ve a su izquierda en el HUD).
pub const MAX_NOMBRE_WIDGET: usize = 24;
/// Largo de la unidad de un widget `numero` o `barra` (`clips`, `%`, `min`…).
pub const MAX_UNIDAD: usize = 8;
/// Decimales que puede mostrar un widget `numero` o `barra`.
pub const MAX_DECIMALES: u8 = 3;
/// Lo más grande (en valor absoluto) que puede ser el `min` o el `max` de una barra.
pub const MAX_ABS_WIDGET: f64 = 1e9;
/// Lo más grande (en valor absoluto) que muestra un widget `numero`.
pub const MAX_ABS_NUMERO: f64 = 1e12;

/// Los íconos que puede llevar un comando o un widget: los de la app, por su nombre. Una extensión
/// no trae imágenes para esto (así no puede imitar los de la app ni meter algo ilegible).
pub const ICONOS: [&str; 20] = [
    "comando", "estrella", "reloj", "idea", "pulso", "grafica", "marcador", "clip", "pelicula",
    "grabar", "mando", "recargar", "destellos", "sol", "luna", "mas", "listo", "info", "editar",
    "usuarios",
];
/// El ícono de un comando que no dice cuál.
pub const ICONO_COMANDO: &str = "comando";

/// Lo que una extensión puede pedir (las que esta versión sabe dar). Las de eventos, avisos,
/// almacén, ajustes, menú y HUD necesitan código (`mundo` y `extension.wasm`); las del menú y el
/// HUD, del mundo 0.2 o más nuevo. Las demás del diseño (`red`…) llegan en las fases siguientes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Capacidad {
    /// Temas de color (`temas/*.toml`).
    Temas,
    /// Fondos de Inicio (`[[fondos]]`).
    Fondos,
    /// Sesiones iniciadas y terminadas.
    EventosSesion,
    /// Cambios de estado de las consolas.
    EventosConsola,
    /// Clips guardados y grabaciones.
    EventosGrabacion,
    /// Avisos de la app.
    Notificar,
    /// Datos propios (hasta 1 MiB).
    Almacen,
    /// Sus ajustes, declarados en `[[ajustes]]`.
    Ajustes,
    /// Comandos en el menú del stream, declarados en `[[comandos]]` (mundo 0.2).
    MenuStream,
    /// Widgets en el HUD del stream, declarados en `[[widgets]]` (mundo 0.2).
    Hud,
}

impl Capacidad {
    pub const TODAS: [Capacidad; 10] = [
        Capacidad::Temas,
        Capacidad::Fondos,
        Capacidad::EventosSesion,
        Capacidad::EventosConsola,
        Capacidad::EventosGrabacion,
        Capacidad::Notificar,
        Capacidad::Almacen,
        Capacidad::Ajustes,
        Capacidad::MenuStream,
        Capacidad::Hud,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Capacidad::Temas => "temas",
            Capacidad::Fondos => "fondos",
            Capacidad::EventosSesion => "eventos.sesion",
            Capacidad::EventosConsola => "eventos.consola",
            Capacidad::EventosGrabacion => "eventos.grabacion",
            Capacidad::Notificar => "notificar",
            Capacidad::Almacen => "almacen",
            Capacidad::Ajustes => "ajustes",
            Capacidad::MenuStream => "menu.stream",
            Capacidad::Hud => "hud",
        }
    }

    pub fn de(id: &str) -> Option<Capacidad> {
        Self::TODAS.into_iter().find(|c| c.id() == id)
    }

    /// ¿Solo tiene sentido con código?
    pub fn de_codigo(self) -> bool {
        !matches!(self, Capacidad::Temas | Capacidad::Fondos)
    }

    /// La primera versión del mundo que la tiene (`None`: cualquiera, o no lleva código).
    pub fn mundo_minimo(self) -> Option<VersionMundo> {
        match self {
            Capacidad::MenuStream | Capacidad::Hud => Some(VersionMundo::V0_2),
            _ => None,
        }
    }
}

/// Un comando del menú del stream (`[[comandos]]`). La app dibuja su fila (en el grupo de la
/// extensión) y, al elegirla, llama a `al-comando` con su `id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComandoDeclarado {
    /// Las reglas del `id` de un tema (hasta 32).
    pub id: String,
    pub nombre: String,
    /// Uno de [`ICONOS`].
    pub icono: &'static str,
}

/// Cómo se dibuja un widget del HUD.
#[derive(Debug, Clone, PartialEq)]
pub enum TipoWidget {
    /// Un texto corto.
    Texto,
    /// Un número con `decimales` y su `unidad` (puede quedar vacía).
    Numero { decimales: u8, unidad: String },
    /// Una barra de `min` a `max`, con el número al lado.
    Barra { min: f64, max: f64, decimales: u8, unidad: String },
}

/// Un widget del HUD del stream (`[[widgets]]`). La app lo dibuja; la extensión solo pone su
/// valor.
#[derive(Debug, Clone, PartialEq)]
pub struct WidgetDeclarado {
    /// Las reglas del `id` de un tema (hasta 32).
    pub id: String,
    /// Hasta [`MAX_NOMBRE_WIDGET`].
    pub nombre: String,
    /// Uno de [`ICONOS`], o ninguno.
    pub icono: Option<&'static str>,
    pub tipo: TipoWidget,
}

impl WidgetDeclarado {
    /// El valor `v` acotado a lo que puede mostrar (entre `min` y `max` en una barra, y nunca más
    /// de [`MAX_ABS_NUMERO`]), o `None` si no es un número o el widget es de texto.
    pub fn acotar(&self, v: f64) -> Option<f64> {
        if !v.is_finite() {
            return None;
        }
        match &self.tipo {
            TipoWidget::Texto => None,
            TipoWidget::Numero { .. } => Some(v.clamp(-MAX_ABS_NUMERO, MAX_ABS_NUMERO)),
            TipoWidget::Barra { min, max, .. } => Some(v.clamp(*min, *max)),
        }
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
    /// `mundo = "<paquete WIT>@<versión>"`, tal como viene: lleva código (`extension.wasm`).
    pub mundo: Option<String>,
    pub fondos: Vec<FondoDeclarado>,
    /// Los ajustes que declara (`[[ajustes]]`), en orden.
    pub ajustes: Vec<AjusteDeclarado>,
    /// Sus comandos del menú del stream (`[[comandos]]`), en orden.
    pub comandos: Vec<ComandoDeclarado>,
    /// Sus widgets del HUD (`[[widgets]]`), en orden.
    pub widgets: Vec<WidgetDeclarado>,
}

/// Qué tipo de control es un ajuste y sus valores posibles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TipoAjuste {
    /// Sí o no.
    Interruptor { defecto: bool },
    /// Un número entero entre `min` y `max`, de `paso` en `paso`.
    Numero { min: i64, max: i64, paso: i64, defecto: i64 },
    /// Una de varias opciones: `(id, nombre)`.
    Lista { opciones: Vec<(String, String)>, defecto: String },
    /// Un texto de una línea, de hasta `max` caracteres.
    Texto { max: usize, defecto: String },
}

/// Un ajuste que declara el manifiesto. El usuario lo cambia en Ajustes › Extensiones; la
/// extensión solo lo lee (capacidad `ajustes`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AjusteDeclarado {
    /// `a-z`, `0-9`, `.`, `_` y `-`, de 1 a [`MAX_CLAVE`].
    pub clave: String,
    pub nombre: String,
    /// Puede quedar vacía.
    pub descripcion: String,
    pub tipo: TipoAjuste,
}

impl AjusteDeclarado {
    /// El valor de entrada, como lo ve la extensión.
    pub fn defecto(&self) -> String {
        match &self.tipo {
            TipoAjuste::Interruptor { defecto } => defecto.to_string(),
            TipoAjuste::Numero { defecto, .. } => defecto.to_string(),
            TipoAjuste::Lista { defecto, .. } | TipoAjuste::Texto { defecto, .. } => defecto.clone(),
        }
    }

    /// `valor` si vale para este ajuste (ya normalizado), o `None`.
    pub fn normalizar(&self, valor: &str) -> Option<String> {
        match &self.tipo {
            TipoAjuste::Interruptor { .. } => match valor {
                "true" | "false" => Some(valor.to_owned()),
                _ => None,
            },
            TipoAjuste::Numero { min, max, .. } => {
                let n: i64 = valor.trim().parse().ok()?;
                (*min..=*max).contains(&n).then(|| n.to_string())
            }
            TipoAjuste::Lista { opciones, .. } => {
                opciones.iter().any(|(id, _)| id == valor).then(|| valor.to_owned())
            }
            TipoAjuste::Texto { max, .. } => {
                let limpio: String = valor
                    .chars()
                    .map(|c| if caracter_raro(c) { ' ' } else { c })
                    .collect();
                (limpio.chars().count() <= *max).then_some(limpio)
            }
        }
    }
}

/// Clave de un ajuste o del almacén: `a-z`, `0-9`, `.`, `_` y `-`, de 1 a [`MAX_CLAVE`].
pub fn clave_valida(s: &str) -> bool {
    (1..=MAX_CLAVE).contains(&s.len())
        && s
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-'))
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
    /// Pide una capacidad que necesita código, pero no trae `mundo`.
    SinCodigo(Capacidad),
    /// Dos ajustes con la misma clave.
    AjusteRepetido(String),
    /// Más de [`MAX_AJUSTES`] ajustes.
    DemasiadosAjustes,
    /// Dos entradas de `[[clave]]` (`comandos`, `widgets`) con el mismo `id`.
    Repetido { clave: &'static str, id: String },
    /// Más entradas de `[[clave]]` de las que se pueden (`max`).
    Demasiados { clave: &'static str, max: usize },
    /// Pide una capacidad que necesita una versión del mundo más nueva que la de `mundo`.
    NecesitaMundo(Capacidad),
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
            ErrorManifiesto::SinCodigo(c) => {
                write!(f, "`{}` needs code (`mundo` and {})", c.id(), crate::codigo::ARCHIVO)
            }
            ErrorManifiesto::AjusteRepetido(k) => write!(f, "two options with key `{k}`"),
            ErrorManifiesto::DemasiadosAjustes => write!(f, "more than {MAX_AJUSTES} options"),
            ErrorManifiesto::Repetido { clave, id } => write!(f, "two [[{clave}]] with id `{id}`"),
            ErrorManifiesto::Demasiados { clave, max } => write!(f, "more than {max} [[{clave}]]"),
            ErrorManifiesto::NecesitaMundo(c) => write!(
                f,
                "`{}` needs `mundo` {} or newer",
                c.id(),
                c.mundo_minimo().unwrap_or(VersionMundo::ULTIMA).texto()
            ),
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
    /// Su código es para otro mundo o para otra versión del mundo (lo que dice `mundo`).
    Mundo(String),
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
            Incompatible::Mundo(m) => {
                let p = crate::marca::PAQUETE_WIT;
                write!(f, "code made for `{m}` (this app runs {p}@{})", crate::codigo::versiones_que_se_dan())
            }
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

/// ¿Un carácter que no se dibuja como texto normal? Los de control y los que cambian la dirección
/// del texto (con ellos un nombre se podría leer al revés de lo que es).
pub fn caracter_raro(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
}

/// Texto sin espacios a los lados, con los caracteres raros (ver [`caracter_raro`]) cambiados por
/// espacios, de hasta `max` caracteres.
pub(crate) fn texto(v: Option<&toml::Value>, max: usize) -> Option<String> {
    let s: String = v?
        .as_str()?
        .trim()
        .chars()
        .map(|c| if caracter_raro(c) { ' ' } else { c })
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
    let mundo = match t.get("mundo") {
        None => None,
        Some(Value::String(s)) if !s.trim().is_empty() && s.len() <= 100 => {
            Some(s.trim().to_owned())
        }
        _ => return Err(ErrorManifiesto::Invalido("mundo")),
    };
    if mundo.is_none() {
        if let Some(c) = capacidades.iter().find(|c| c.de_codigo()) {
            return Err(ErrorManifiesto::SinCodigo(*c));
        }
    }
    // Lo del menú y el HUD no existe en un mundo anterior (un mundo que esta app no conoce queda
    // incompatible, no mal escrito).
    if let Some(v) = mundo.as_deref().and_then(version_del_mundo) {
        if let Some(c) = capacidades.iter().find(|c| c.mundo_minimo().is_some_and(|m| m > v)) {
            return Err(ErrorManifiesto::NecesitaMundo(*c));
        }
    }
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
    let ajustes = match t.get("ajustes") {
        None => Vec::new(),
        Some(Value::Array(lista)) => {
            if lista.len() > MAX_AJUSTES {
                return Err(ErrorManifiesto::DemasiadosAjustes);
            }
            let mut ajustes: Vec<AjusteDeclarado> = Vec::new();
            for v in lista {
                let a = ajuste(v)?;
                if ajustes.iter().any(|b| b.clave == a.clave) {
                    return Err(ErrorManifiesto::AjusteRepetido(a.clave));
                }
                ajustes.push(a);
            }
            ajustes
        }
        _ => return Err(ErrorManifiesto::Invalido("ajustes")),
    };
    if !ajustes.is_empty() && !capacidades.contains(&Capacidad::Ajustes) {
        return Err(ErrorManifiesto::Invalido("ajustes"));
    }
    let comandos = lista(&t, "comandos", MAX_COMANDOS, comando, |c| &c.id)?;
    if !comandos.is_empty() && !capacidades.contains(&Capacidad::MenuStream) {
        return Err(ErrorManifiesto::Invalido("comandos"));
    }
    let widgets = lista(&t, "widgets", MAX_WIDGETS, widget, |w| &w.id)?;
    if !widgets.is_empty() && !capacidades.contains(&Capacidad::Hud) {
        return Err(ErrorManifiesto::Invalido("widgets"));
    }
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
        mundo,
        fondos,
        ajustes,
        comandos,
        widgets,
    })
}

/// Una lista `[[clave]]` de hasta `max` entradas, leídas con `leer`, sin dos con el mismo id.
fn lista<T>(
    t: &toml::Table,
    clave: &'static str,
    max: usize,
    leer: fn(&toml::Value) -> Result<T, ErrorManifiesto>,
    id: fn(&T) -> &String,
) -> Result<Vec<T>, ErrorManifiesto> {
    let lista = match t.get(clave) {
        None => return Ok(Vec::new()),
        Some(toml::Value::Array(l)) => l,
        _ => return Err(ErrorManifiesto::Invalido(clave)),
    };
    if lista.len() > max {
        return Err(ErrorManifiesto::Demasiados { clave, max });
    }
    let mut v: Vec<T> = Vec::new();
    for x in lista {
        let x = leer(x)?;
        if v.iter().any(|y| id(y) == id(&x)) {
            return Err(ErrorManifiesto::Repetido { clave, id: id(&x).clone() });
        }
        v.push(x);
    }
    Ok(v)
}

/// El `icono` de la tabla `t` (uno de [`ICONOS`]), o `None` si no hay.
fn icono(t: &toml::Table, error: &'static str) -> Result<Option<&'static str>, ErrorManifiesto> {
    match t.get("icono") {
        None => Ok(None),
        Some(toml::Value::String(s)) => {
            ICONOS.iter().copied().find(|i| i == s).map(Some).ok_or(ErrorManifiesto::Invalido(error))
        }
        Some(_) => Err(ErrorManifiesto::Invalido(error)),
    }
}

fn comando(v: &toml::Value) -> Result<ComandoDeclarado, ErrorManifiesto> {
    let t = v.as_table().ok_or(ErrorManifiesto::Invalido("comandos"))?;
    let id = t
        .get("id")
        .and_then(toml::Value::as_str)
        .filter(|s| id_local_valido(s))
        .ok_or(ErrorManifiesto::Invalido("comandos.id"))?
        .to_owned();
    let nombre = texto(t.get("nombre"), comunidad::MAX_TEXTO)
        .filter(|s| !s.is_empty())
        .ok_or(ErrorManifiesto::Invalido("comandos.nombre"))?;
    let icono = icono(t, "comandos.icono")?.unwrap_or(ICONO_COMANDO);
    Ok(ComandoDeclarado { id, nombre, icono })
}

fn widget(v: &toml::Value) -> Result<WidgetDeclarado, ErrorManifiesto> {
    use toml::Value;
    let t = v.as_table().ok_or(ErrorManifiesto::Invalido("widgets"))?;
    let id = t
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| id_local_valido(s))
        .ok_or(ErrorManifiesto::Invalido("widgets.id"))?
        .to_owned();
    let nombre = texto(t.get("nombre"), MAX_NOMBRE_WIDGET)
        .filter(|s| !s.is_empty())
        .ok_or(ErrorManifiesto::Invalido("widgets.nombre"))?;
    let icono = icono(t, "widgets.icono")?;
    let decimales = match t.get("decimales") {
        None => 0,
        Some(Value::Integer(n)) if (0..=i64::from(MAX_DECIMALES)).contains(n) => *n as u8,
        _ => return Err(ErrorManifiesto::Invalido("widgets.decimales")),
    };
    let unidad = match t.get("unidad") {
        None => String::new(),
        v => texto(v, MAX_UNIDAD).ok_or(ErrorManifiesto::Invalido("widgets.unidad"))?,
    };
    let numero = |k: &'static str, defecto: f64| -> Result<f64, ErrorManifiesto> {
        match t.get(k) {
            None => Ok(defecto),
            Some(v) => v
                .as_float()
                .or_else(|| v.as_integer().map(|i| i as f64))
                .filter(|n| n.is_finite() && n.abs() <= MAX_ABS_WIDGET)
                .ok_or(ErrorManifiesto::Invalido("widgets.barra")),
        }
    };
    let tipo = match t.get("tipo").and_then(Value::as_str) {
        Some("texto") => TipoWidget::Texto,
        Some("numero") => TipoWidget::Numero { decimales, unidad },
        Some("barra") => {
            let (min, max) = (numero("min", 0.0)?, numero("max", 100.0)?);
            if min >= max {
                return Err(ErrorManifiesto::Invalido("widgets.barra"));
            }
            TipoWidget::Barra { min, max, decimales, unidad }
        }
        _ => return Err(ErrorManifiesto::Invalido("widgets.tipo")),
    };
    Ok(WidgetDeclarado { id, nombre, icono, tipo })
}

fn ajuste(v: &toml::Value) -> Result<AjusteDeclarado, ErrorManifiesto> {
    use toml::Value;
    let t = v.as_table().ok_or(ErrorManifiesto::Invalido("ajustes"))?;
    let clave = t
        .get("clave")
        .and_then(Value::as_str)
        .filter(|s| clave_valida(s))
        .ok_or(ErrorManifiesto::Invalido("ajustes.clave"))?
        .to_owned();
    let nombre = texto(t.get("nombre"), comunidad::MAX_TEXTO)
        .filter(|s| !s.is_empty())
        .ok_or(ErrorManifiesto::Invalido("ajustes.nombre"))?;
    let descripcion = match t.get("descripcion") {
        None => String::new(),
        v => texto(v, MAX_DESCRIPCION).ok_or(ErrorManifiesto::Invalido("ajustes.descripcion"))?,
    };
    let entero = |k: &'static str| -> Result<Option<i64>, ErrorManifiesto> {
        match t.get(k) {
            None => Ok(None),
            Some(Value::Integer(n)) if n.unsigned_abs() <= 1_000_000_000 => Ok(Some(*n)),
            _ => Err(ErrorManifiesto::Invalido("ajustes.numero")),
        }
    };
    let tipo = match t.get("tipo").and_then(Value::as_str) {
        Some("interruptor") => TipoAjuste::Interruptor {
            defecto: match t.get("defecto") {
                None => false,
                Some(Value::Boolean(b)) => *b,
                _ => return Err(ErrorManifiesto::Invalido("ajustes.defecto")),
            },
        },
        Some("numero") => {
            let min = entero("min")?.unwrap_or(0);
            let max = entero("max")?.unwrap_or(100);
            let paso = entero("paso")?.unwrap_or(1);
            let defecto = match t.get("defecto") {
                None => min,
                Some(Value::Integer(n)) => *n,
                _ => return Err(ErrorManifiesto::Invalido("ajustes.defecto")),
            };
            if min >= max || paso < 1 || paso > max - min || !(min..=max).contains(&defecto) {
                return Err(ErrorManifiesto::Invalido("ajustes.numero"));
            }
            TipoAjuste::Numero { min, max, paso, defecto }
        }
        Some("lista") => {
            let lista = t
                .get("opciones")
                .and_then(Value::as_array)
                .filter(|l| (1..=MAX_OPCIONES).contains(&l.len()))
                .ok_or(ErrorManifiesto::Invalido("ajustes.opciones"))?;
            let mut opciones: Vec<(String, String)> = Vec::new();
            for o in lista {
                let o = o.as_table().ok_or(ErrorManifiesto::Invalido("ajustes.opciones"))?;
                let id = o
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|s| clave_valida(s) && !opciones.iter().any(|(i, _)| i == s))
                    .ok_or(ErrorManifiesto::Invalido("ajustes.opciones"))?;
                let nombre = texto(o.get("nombre"), comunidad::MAX_TEXTO)
                    .filter(|s| !s.is_empty())
                    .ok_or(ErrorManifiesto::Invalido("ajustes.opciones"))?;
                opciones.push((id.to_owned(), nombre));
            }
            let defecto = match t.get("defecto") {
                None => opciones[0].0.clone(),
                Some(Value::String(s)) if opciones.iter().any(|(i, _)| i == s) => s.clone(),
                _ => return Err(ErrorManifiesto::Invalido("ajustes.defecto")),
            };
            TipoAjuste::Lista { opciones, defecto }
        }
        Some("texto") => {
            let max = match t.get("max") {
                None => MAX_TEXTO_AJUSTE,
                Some(Value::Integer(n)) if (1..=MAX_TEXTO_AJUSTE as i64).contains(n) => {
                    *n as usize
                }
                _ => return Err(ErrorManifiesto::Invalido("ajustes.max")),
            };
            let defecto = match t.get("defecto") {
                None => String::new(),
                v => texto(v, max).ok_or(ErrorManifiesto::Invalido("ajustes.defecto"))?,
            };
            TipoAjuste::Texto { max, defecto }
        }
        _ => return Err(ErrorManifiesto::Invalido("ajustes.tipo")),
    };
    Ok(AjusteDeclarado { clave, nombre, descripcion, tipo })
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
        if let Some(m) = &self.mundo {
            if !mundo_que_se_da(m) {
                return Some(Incompatible::Mundo(m.clone()));
            }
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

    /// ¿Lleva código?
    pub fn con_codigo(&self) -> bool {
        self.mundo.is_some()
    }

    pub fn ajuste(&self, clave: &str) -> Option<&AjusteDeclarado> {
        self.ajustes.iter().find(|a| a.clave == clave)
    }

    /// La versión del mundo de su código, si es una que da esta app.
    pub fn version_mundo(&self) -> Option<VersionMundo> {
        self.mundo.as_deref().and_then(version_del_mundo)
    }
}

/// La versión de `mundo` (`<paquete>@<versión>`) si es del paquete de la app y una que da.
pub fn version_del_mundo(mundo: &str) -> Option<VersionMundo> {
    let version = mundo.strip_prefix(crate::marca::PAQUETE_WIT)?.strip_prefix('@')?;
    VersionMundo::de(version)
}

/// ¿`mundo` (`<paquete>@<versión>`) es uno que esta app sabe dar? El mismo paquete y una de sus
/// series 0.x (ver [`VersionMundo`]), no más nueva.
pub fn mundo_que_se_da(mundo: &str) -> bool {
    version_del_mundo(mundo).is_some()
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
        assert_eq!(m.incompatible(), Some(Incompatible::Mundo("x:y@0.1.0".into())));
        let p = crate::marca::PAQUETE_WIT;
        for (mundo, sirve) in [
            ("0.1.0", true),
            ("0.1.1", false),
            ("0.2.0", true),
            ("0.2.1", false),
            ("0.3.0", false),
            ("1.0.0", false),
            ("0.1.0-rc.1", false),
            ("x", false),
        ] {
            let m = leer(&format!("mundo = \"{p}@{mundo}\"\n{MINIMO}")).unwrap();
            assert_eq!(m.incompatible().is_none(), sirve, "{mundo}");
            assert!(m.con_codigo());
        }
        let m = leer(&MINIMO.replace("[\"temas\", \"fondos\"]", "[\"temas\", \"red\"]")).unwrap();
        assert!(!m.con_codigo());
        assert_eq!(m.incompatible(), Some(Incompatible::Capacidad("red".into())));
        let m = leer(&format!("app = \">=99\"\n{MINIMO}")).unwrap();
        assert_eq!(m.incompatible(), Some(Incompatible::VersionApp(">=99".into())));
        let m = leer(&format!("app = \">=1.0, <99\"\n{MINIMO}")).unwrap();
        assert!(m.incompatible().is_none());
    }

    const CON_CODIGO: &str = r#"
formato = 1
id = "contador"
nombre = "Contador"
version = "1.0.0"
autor = "Alguien"
licencia = "MIT"
mundo = "axolot:extension@0.1.0"
capacidades = ["eventos.grabacion", "notificar", "ajustes", "almacen"]

[[ajustes]]
clave = "avisar"
tipo = "interruptor"
nombre = "Avisar"
defecto = true

[[ajustes]]
clave = "cada"
tipo = "numero"
nombre = "Cada cuántos clips"
min = 1
max = 50
defecto = 5

[[ajustes]]
clave = "tono"
tipo = "lista"
nombre = "Tono"
opciones = [{ id = "corto", nombre = "Corto" }, { id = "largo", nombre = "Largo" }]

[[ajustes]]
clave = "firma"
tipo = "texto"
nombre = "Firma"
max = 20
"#;

    #[test]
    fn con_codigo_y_ajustes() {
        let m = leer(CON_CODIGO).unwrap();
        assert!(m.incompatible().is_none(), "{:?}", m.incompatible());
        assert_eq!(
            m.capacidades,
            [Capacidad::EventosGrabacion, Capacidad::Notificar, Capacidad::Almacen, Capacidad::Ajustes]
        );
        assert_eq!(m.ajustes.len(), 4);
        let a = |k| m.ajuste(k).unwrap();
        assert_eq!(a("avisar").defecto(), "true");
        assert_eq!(a("cada").defecto(), "5");
        assert_eq!(a("tono").defecto(), "corto");
        assert_eq!(a("firma").defecto(), "");
        assert_eq!(a("avisar").normalizar("false").as_deref(), Some("false"));
        assert_eq!(a("avisar").normalizar("1"), None);
        assert_eq!(a("cada").normalizar(" 7 ").as_deref(), Some("7"));
        assert_eq!(a("cada").normalizar("51"), None);
        assert_eq!(a("cada").normalizar("x"), None);
        assert_eq!(a("tono").normalizar("largo").as_deref(), Some("largo"));
        assert_eq!(a("tono").normalizar("otro"), None);
        assert_eq!(a("firma").normalizar("a\nb").as_deref(), Some("a b"));
        assert_eq!(a("firma").normalizar(&"x".repeat(21)), None);
        for c in Capacidad::TODAS {
            assert_eq!(Capacidad::de(c.id()), Some(c));
        }
    }

    const CON_MENU_Y_HUD: &str = r#"
formato = 1
id = "marcas"
nombre = "Marcas"
version = "1.0.0"
autor = "Alguien"
licencia = "MIT"
mundo = "axolot:extension@0.2.0"
capacidades = ["menu.stream", "hud"]

[[comandos]]
id = "marcar"
nombre = "Marcar el momento"
icono = "marcador"

[[comandos]]
id = "borrar"
nombre = "Borrar las marcas"

[[widgets]]
id = "marcas"
tipo = "numero"
nombre = "Marcas"
icono = "marcador"

[[widgets]]
id = "meta"
tipo = "barra"
nombre = "Meta"
min = 0
max = 5.5
decimales = 1
unidad = "clips"

[[widgets]]
id = "ultima"
tipo = "texto"
nombre = "Última"
"#;

    #[test]
    fn comandos_y_widgets() {
        let m = leer(CON_MENU_Y_HUD).unwrap();
        assert!(m.incompatible().is_none(), "{:?}", m.incompatible());
        assert_eq!(m.capacidades, [Capacidad::MenuStream, Capacidad::Hud]);
        assert_eq!(m.version_mundo(), Some(VersionMundo::V0_2));
        assert_eq!(
            m.comandos,
            [
                ComandoDeclarado { id: "marcar".into(), nombre: "Marcar el momento".into(), icono: "marcador" },
                ComandoDeclarado { id: "borrar".into(), nombre: "Borrar las marcas".into(), icono: ICONO_COMANDO },
            ]
        );
        assert_eq!(m.widgets.len(), 3);
        assert_eq!(m.widgets[0].tipo, TipoWidget::Numero { decimales: 0, unidad: String::new() });
        assert_eq!(
            m.widgets[1].tipo,
            TipoWidget::Barra { min: 0.0, max: 5.5, decimales: 1, unidad: "clips".into() }
        );
        assert_eq!((m.widgets[1].icono, m.widgets[2].icono), (None, None));
        assert_eq!(m.widgets[2].tipo, TipoWidget::Texto);
        // Acotar: en la barra, a su rango; NaN e infinito no son números; el texto no tiene.
        let (numero, barra, texto) = (&m.widgets[0], &m.widgets[1], &m.widgets[2]);
        assert_eq!(barra.acotar(9.0), Some(5.5));
        assert_eq!(barra.acotar(-1.0), Some(0.0));
        assert_eq!(numero.acotar(1e300), Some(MAX_ABS_NUMERO));
        assert_eq!(numero.acotar(f64::NAN), None);
        assert_eq!(numero.acotar(f64::INFINITY), None);
        assert_eq!(texto.acotar(1.0), None);
        for c in Capacidad::TODAS {
            assert_eq!(Capacidad::de(c.id()), Some(c));
        }
    }

    #[test]
    fn los_comandos_y_los_widgets_se_comprueban() {
        let caso = |t: String| leer(&t).unwrap_err();
        // Sin pedir su capacidad.
        assert_eq!(caso(CON_MENU_Y_HUD.replace("\"menu.stream\", ", "")), ErrorManifiesto::Invalido("comandos"));
        assert_eq!(caso(CON_MENU_Y_HUD.replace(", \"hud\"", "")), ErrorManifiesto::Invalido("widgets"));
        // Con el mundo 0.1 no existen; sin mundo, no hay código.
        assert_eq!(
            caso(CON_MENU_Y_HUD.replace("@0.2.0", "@0.1.0")),
            ErrorManifiesto::NecesitaMundo(Capacidad::MenuStream)
        );
        assert_eq!(
            caso(CON_MENU_Y_HUD.replace("mundo = \"axolot:extension@0.2.0\"\n", "")),
            ErrorManifiesto::SinCodigo(Capacidad::MenuStream)
        );
        // Con un mundo que esta app no conoce: se lee, pero queda incompatible.
        let m = leer(&CON_MENU_Y_HUD.replace("@0.2.0", "@0.9.0")).unwrap();
        assert!(matches!(m.incompatible(), Some(Incompatible::Mundo(_))));
        assert_eq!(
            caso(CON_MENU_Y_HUD.replace("id = \"borrar\"", "id = \"marcar\"")),
            ErrorManifiesto::Repetido { clave: "comandos", id: "marcar".into() }
        );
        assert_eq!(
            caso(CON_MENU_Y_HUD.replace("id = \"ultima\"", "id = \"meta\"")),
            ErrorManifiesto::Repetido { clave: "widgets", id: "meta".into() }
        );
        for (de, a, error) in [
            ("id = \"marcar\"", "id = \"Marcar\"", "comandos.id"),
            ("id = \"marcar\"", "id = \"\"", "comandos.id"),
            ("nombre = \"Marcar el momento\"", "nombre = \"  \"", "comandos.nombre"),
            ("nombre = \"Marcar el momento\"", "nombre = \"Un nombre larguísimo que no entra en la fila\"", "comandos.nombre"),
            ("icono = \"marcador\"\n\n[[comandos]]", "icono = \"https://example.com/x.png\"\n\n[[comandos]]", "comandos.icono"),
            ("icono = \"marcador\"\n\n[[comandos]]", "icono = 3\n\n[[comandos]]", "comandos.icono"),
            ("tipo = \"numero\"", "tipo = \"imagen\"", "widgets.tipo"),
            ("nombre = \"Meta\"", "nombre = \"Un nombre demasiado largo\"", "widgets.nombre"),
            ("decimales = 1", "decimales = 4", "widgets.decimales"),
            ("decimales = 1", "decimales = -1", "widgets.decimales"),
            ("unidad = \"clips\"", "unidad = \"muchísimos\"", "widgets.unidad"),
            ("max = 5.5", "max = 0", "widgets.barra"),
            ("max = 5.5", "max = 1e12", "widgets.barra"),
            ("max = 5.5", "max = nan", "widgets.barra"),
            ("max = 5.5", "max = \"5\"", "widgets.barra"),
        ] {
            assert_eq!(caso(CON_MENU_Y_HUD.replacen(de, a, 1)), ErrorManifiesto::Invalido(error), "{a}");
        }
        let muchos: String = (0..MAX_COMANDOS)
            .map(|i| format!("\n[[comandos]]\nid = \"c{i}\"\nnombre = \"C\"\n"))
            .collect();
        assert_eq!(
            caso(format!("{CON_MENU_Y_HUD}{muchos}")),
            ErrorManifiesto::Demasiados { clave: "comandos", max: MAX_COMANDOS }
        );
        let muchos: String = (0..MAX_WIDGETS)
            .map(|i| format!("\n[[widgets]]\nid = \"w{i}\"\ntipo = \"texto\"\nnombre = \"W\"\n"))
            .collect();
        assert_eq!(
            caso(format!("{CON_MENU_Y_HUD}{muchos}")),
            ErrorManifiesto::Demasiados { clave: "widgets", max: MAX_WIDGETS }
        );
        // Los caracteres que cambian la dirección del texto no llegan a los nombres.
        let m = leer(&CON_MENU_Y_HUD.replace("Marcar el momento", "Marcar\u{202e}otnemom")).unwrap();
        assert_eq!(m.comandos[0].nombre, "Marcar otnemom");
    }

    #[test]
    fn el_codigo_y_los_ajustes_se_comprueban() {
        let caso = |t: String| leer(&t).unwrap_err();
        // Capacidades de código sin `mundo`.
        assert_eq!(
            caso(CON_CODIGO.replace("mundo = \"axolot:extension@0.1.0\"\n", "")),
            ErrorManifiesto::SinCodigo(Capacidad::EventosGrabacion)
        );
        assert_eq!(caso(CON_CODIGO.replace("\"axolot:extension@0.1.0\"", "3")), ErrorManifiesto::Invalido("mundo"));
        // Ajustes sin pedir `ajustes`.
        assert_eq!(
            caso(CON_CODIGO.replace("\"ajustes\", ", "")),
            ErrorManifiesto::Invalido("ajustes")
        );
        assert_eq!(
            caso(CON_CODIGO.replace("clave = \"cada\"", "clave = \"avisar\"")),
            ErrorManifiesto::AjusteRepetido("avisar".into())
        );
        for (de, a, error) in [
            ("clave = \"cada\"", "clave = \"Cada\"", "ajustes.clave"),
            ("clave = \"cada\"", "clave = \"\"", "ajustes.clave"),
            ("tipo = \"numero\"", "tipo = \"boton\"", "ajustes.tipo"),
            ("max = 50", "max = 1", "ajustes.numero"),
            ("defecto = 5", "defecto = 99", "ajustes.numero"),
            ("defecto = 5", "defecto = \"5\"", "ajustes.defecto"),
            ("defecto = true", "defecto = \"si\"", "ajustes.defecto"),
            ("max = 20", "max = 0", "ajustes.max"),
            ("max = 20", "max = 9999", "ajustes.max"),
            ("{ id = \"largo\", nombre = \"Largo\" }", "{ id = \"corto\", nombre = \"Otra\" }", "ajustes.opciones"),
            ("nombre = \"Tono\"", "nombre = \"  \"", "ajustes.nombre"),
        ] {
            assert_eq!(caso(CON_CODIGO.replacen(de, a, 1)), ErrorManifiesto::Invalido(error), "{a}");
        }
        let muchos: String = (0..=MAX_AJUSTES)
            .map(|i| format!("\n[[ajustes]]\nclave = \"k{i}\"\ntipo = \"interruptor\"\nnombre = \"K\"\n"))
            .collect();
        assert_eq!(caso(format!("{CON_CODIGO}{muchos}")), ErrorManifiesto::DemasiadosAjustes);
    }
}
