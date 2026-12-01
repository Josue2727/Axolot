//! Temas de la comunidad: archivos `*.toml` en la carpeta `temas` de los datos de Axolot
//! ([`carpeta`]), que se leen al arrancar. El formato está en `docs/TEMAS.md` (en inglés,
//! `docs/THEMES.md`).
//!
//! Un archivo inválido se salta: queda en el registro (en inglés) y en el [`Informe`], que la app
//! muestra en un aviso, y nunca rompe la app. Las claves desconocidas se ignoran. Los ids no
//! pueden pisar los de los temas integrados.

use std::fmt::{self, Write as _};
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

use super::{contraste, Comunidad, Tema, TEMAS};

/// Versión del formato que lee esta versión de Axolot (`formato = 1`).
pub const FORMATO: i64 = 1;
/// Tamaño máximo de un `.toml`.
pub const MAX_ARCHIVO: u64 = 64 * 1024;
/// Cuántos temas de la comunidad se cargan como mucho.
pub const MAX_TEMAS: usize = 100;
/// Largo máximo del id (en bytes: solo ASCII).
pub const MAX_ID: usize = 32;
/// Largo máximo del nombre y del autor, en caracteres.
pub const MAX_TEXTO: usize = 40;
/// Tamaño máximo de la imagen de fondo.
pub const MAX_FONDO: u64 = 8 * 1024 * 1024;
/// Píxeles máximos de la imagen de fondo (los de 3840 × 2160).
pub const MAX_PIXELES: u64 = 3840 * 2160;
/// Lado máximo de la imagen de fondo, en píxeles.
pub const MAX_LADO: u32 = 8192;

/// Colores de `ajolote` (los ids de `chiaki_ui::mascota::PELAJES`; una prueba de chiaki-ui
/// comprueba que coinciden).
pub const AJOLOTES: [&str; 6] = ["rosa", "azul", "jade", "lavanda", "dorado", "blanco"];

/// Extra: `ajolote = "acento"`: un ajolote del color del acento del tema (también `accent`).
pub const AJOLOTE_ACENTO: &str = "acento";

/// Extra: pares de [`CLAVES`] que tienen que leerse bien (texto, fondo, contraste mínimo):
/// el registro avisa de los que no llegan y el editor de paletas los muestra.
pub const CONTRASTES: [(usize, usize, f64); 4] = [(5, 4, 4.5), (7, 0, 4.5), (7, 2, 4.5), (8, 0, 3.0)];

/// Las claves de `[colores]`. Las [`OBLIGATORIOS`] primeras hacen falta; el resto tiene valor
/// por defecto (ver [`por_defecto`]).
pub const CLAVES: [&str; 14] = [
    "bg",
    "sidebar",
    "surface",
    "surface2",
    "accent",
    "accent_text",
    "accent_soft",
    "text_primary",
    "text_secondary",
    "text_disabled",
    "success",
    "warn",
    "danger",
    "info",
];
/// Cuántas de [`CLAVES`] son obligatorias.
pub const OBLIGATORIOS: usize = 9;

/// La carpeta de los temas de la comunidad (`temas` en la carpeta de datos).
pub fn carpeta() -> PathBuf {
    crate::app_paths::path_for("temas")
}

/// Por qué un archivo no se cargó (o, con [`Problema::Fondo`], se cargó sin su fondo). El texto
/// (`Display`) es para el registro, en inglés; la app traduce cada caso para el aviso.
#[derive(Debug)]
pub enum Problema {
    /// No se pudo leer el archivo.
    Leer(io::Error),
    /// Pasa de [`MAX_ARCHIVO`].
    Grande,
    /// TOML mal escrito; `linea` empieza en 1.
    Toml {
        linea: Option<usize>,
        detalle: String,
    },
    /// Falta `formato` o no es un número válido.
    Formato,
    /// `formato` de una versión más nueva de Axolot.
    FormatoNuevo(i64),
    /// Falta `id` o no vale.
    Id,
    /// El `id` es el de un tema integrado.
    IdIntegrado(String),
    /// Un archivo anterior ya usa ese `id`.
    IdRepetido(String),
    /// Falta `nombre`, está vacío o es muy largo.
    Nombre,
    /// `autor` no es texto o es muy largo.
    Autor,
    /// Falta la tabla `[colores]`.
    SinColores,
    /// Falta un color obligatorio.
    FaltaColor(&'static str),
    /// Un color no es `#RRGGBB`.
    Color(&'static str),
    /// `ajolote` no es uno de [`AJOLOTES`], [`AJOLOTE_ACENTO`] ni un color.
    Ajolote(String),
    /// Hay más de [`MAX_TEMAS`]: este y los siguientes no se cargaron.
    Demasiados,
    /// El tema se cargó, pero sin su imagen de fondo.
    Fondo(Fondo),
}

/// Por qué no se usa la imagen de fondo de un tema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fondo {
    /// No es un nombre de archivo simple (sin carpetas).
    Ruta,
    /// No existe junto al `.toml`.
    NoExiste,
    /// No es PNG ni JPEG.
    Tipo,
    /// Pasa de [`MAX_FONDO`].
    Grande,
    /// Pasa de [`MAX_PIXELES`] o de [`MAX_LADO`].
    Medidas,
}

impl Problema {
    /// ¿El tema quedó fuera? (con un problema de fondo, el tema carga igual).
    pub fn descarta(&self) -> bool {
        !matches!(self, Problema::Fondo(_))
    }
}

impl fmt::Display for Problema {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Problema::Leer(e) => write!(f, "could not read the file: {e}"),
            Problema::Grande => write!(f, "larger than {} KiB", MAX_ARCHIVO / 1024),
            Problema::Toml {
                linea: Some(n),
                detalle,
            } => write!(f, "invalid TOML at line {n}: {detalle}"),
            Problema::Toml {
                linea: None,
                detalle,
            } => write!(f, "invalid TOML: {detalle}"),
            Problema::Formato => write!(f, "missing or invalid `formato` (expected {FORMATO})"),
            Problema::FormatoNuevo(n) => {
                write!(
                    f,
                    "format {n} needs a newer Axolot (this one reads {FORMATO})"
                )
            }
            Problema::Id => write!(
                f,
                "missing or invalid `id` (a-z, 0-9, `_` and `-`, up to {MAX_ID})"
            ),
            Problema::IdIntegrado(id) => write!(f, "id `{id}` belongs to a built-in theme"),
            Problema::IdRepetido(id) => write!(f, "id `{id}` is already used by another file"),
            Problema::Nombre => write!(
                f,
                "missing, empty or too long `nombre` (up to {MAX_TEXTO} characters)"
            ),
            Problema::Autor => write!(
                f,
                "`autor` is not text or is longer than {MAX_TEXTO} characters"
            ),
            Problema::SinColores => write!(f, "missing [colores] table"),
            Problema::FaltaColor(k) => write!(f, "missing color `{k}`"),
            Problema::Color(k) => write!(f, "color `{k}` is not #RRGGBB"),
            Problema::Ajolote(v) => write!(f, "unknown `ajolote` `{v}`"),
            Problema::Demasiados => write!(
                f,
                "more than {MAX_TEMAS} community themes; this one and the rest were skipped"
            ),
            Problema::Fondo(e) => write!(f, "background not used: {e}"),
        }
    }
}

impl fmt::Display for Fondo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Fondo::Ruta => write!(f, "it must be a file name next to the .toml"),
            Fondo::NoExiste => write!(f, "file not found"),
            Fondo::Tipo => write!(f, "only PNG and JPEG images"),
            Fondo::Grande => write!(f, "larger than {} MiB", MAX_FONDO / (1024 * 1024)),
            Fondo::Medidas => write!(f, "larger than 3840 × 2160 pixels"),
        }
    }
}

/// Un archivo con problemas.
#[derive(Debug)]
pub struct Aviso {
    /// Nombre del archivo (sin carpeta).
    pub archivo: String,
    pub problema: Problema,
}

/// Lo que pasó al leer la carpeta.
#[derive(Debug, Default)]
pub struct Informe {
    /// Temas cargados.
    pub cargados: usize,
    /// Archivos saltados o cargados sin fondo, en orden.
    pub avisos: Vec<Aviso>,
}

/// Lo que trae un `.toml` válido, antes de registrarlo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leido {
    pub id: String,
    pub nombre: String,
    pub autor: String,
    pub ajolote: &'static str,
    /// En el orden de [`CLAVES`].
    pub colores: [u32; 14],
    /// La imagen de fondo tal como viene (sin comprobar); vacío si `fondo` no es texto.
    pub fondo: Option<String>,
}

/// Lee la carpeta de temas y deja cargados los válidos, en lugar de los que hubiera.
pub fn cargar() -> Informe {
    cargar_de(&carpeta())
}

/// Como [`cargar`], con otra carpeta.
pub fn cargar_de(carpeta: &Path) -> Informe {
    let (temas, informe) = leer_carpeta(carpeta);
    super::registrar(temas);
    informe
}

/// Los temas válidos de `carpeta` (sin registrarlos) y lo que pasó.
fn leer_carpeta(carpeta: &Path) -> (Vec<&'static Tema>, Informe) {
    let mut informe = Informe::default();
    let mut archivos: Vec<PathBuf> = match fs::read_dir(carpeta) {
        Ok(entradas) => entradas
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("toml"))
                    && p.is_file()
            })
            .collect(),
        Err(e) => {
            if e.kind() != io::ErrorKind::NotFound {
                tracing::warn!("themes: could not read {}: {e}", carpeta.display());
            }
            Vec::new()
        }
    };
    archivos.sort();
    let mut temas: Vec<&'static Tema> = Vec::new();
    for ruta in archivos {
        let archivo = ruta
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut avisar = |problema: Problema| {
            tracing::warn!("themes: {archivo}: {problema}");
            informe.avisos.push(Aviso {
                archivo: archivo.clone(),
                problema,
            });
        };
        if temas.len() >= MAX_TEMAS {
            avisar(Problema::Demasiados);
            break;
        }
        let leido = match leer_archivo(&ruta) {
            Ok(l) => l,
            Err(p) => {
                avisar(p);
                continue;
            }
        };
        if temas.iter().any(|t| t.id == leido.id) {
            avisar(Problema::IdRepetido(leido.id));
            continue;
        }
        for (a, b, c) in contrastes_bajos(&leido.colores) {
            tracing::warn!("themes: {archivo}: low contrast between {a} and {b} ({c:.1}:1)");
        }
        let fondo = match leido.fondo.as_deref().map(|f| comprobar_fondo(carpeta, f)) {
            Some(Ok(f)) => Some(f),
            Some(Err(e)) => {
                avisar(Problema::Fondo(e));
                None
            }
            None => None,
        };
        temas.push(leido.fijar(ruta, fondo));
    }
    informe.cargados = temas.len();
    if !temas.is_empty() || !informe.avisos.is_empty() {
        tracing::info!(
            "themes: {} community theme(s) loaded from {}",
            temas.len(),
            carpeta.display()
        );
    }
    (temas, informe)
}

fn leer_archivo(ruta: &Path) -> Result<Leido, Problema> {
    let largo = fs::metadata(ruta).map_err(Problema::Leer)?.len();
    if largo > MAX_ARCHIVO {
        return Err(Problema::Grande);
    }
    let bytes = fs::read(ruta).map_err(Problema::Leer)?;
    let texto = String::from_utf8(bytes).map_err(|_| Problema::Toml {
        linea: None,
        detalle: "not UTF-8".to_owned(),
    })?;
    leer(&texto)
}

/// Lee el texto de un `.toml` de tema (sin mirar el fondo).
pub fn leer(texto: &str) -> Result<Leido, Problema> {
    // El Bloc de notas puede guardar UTF-8 con BOM.
    let texto = texto.strip_prefix('\u{feff}').unwrap_or(texto);
    let tabla: toml::Table = toml::from_str(texto).map_err(|e: toml::de::Error| {
        let linea = e.span().map(|s| {
            let hasta = s.start.min(texto.len());
            texto.as_bytes()[..hasta]
                .iter()
                .filter(|&&b| b == b'\n')
                .count()
                + 1
        });
        Problema::Toml {
            linea,
            detalle: e.message().to_owned(),
        }
    })?;
    use toml::Value;
    match tabla.get("formato") {
        Some(Value::Integer(FORMATO)) => {}
        Some(Value::Integer(n)) if *n > FORMATO => return Err(Problema::FormatoNuevo(*n)),
        _ => return Err(Problema::Formato),
    }
    let id = match tabla.get("id") {
        Some(Value::String(s)) if id_valido(s) => s.clone(),
        _ => return Err(Problema::Id),
    };
    if TEMAS.iter().any(|t| t.id.eq_ignore_ascii_case(&id)) {
        return Err(Problema::IdIntegrado(id));
    }
    let nombre = texto_corto(tabla.get("nombre"))
        .filter(|s| !s.is_empty())
        .ok_or(Problema::Nombre)?;
    let autor = match tabla.get("autor") {
        None => String::new(),
        v => texto_corto(v).ok_or(Problema::Autor)?,
    };
    let ajolote = match tabla.get("ajolote") {
        None => AJOLOTES[0],
        Some(v) => ajolote_de(v.as_str().unwrap_or_default())
            .ok_or_else(|| Problema::Ajolote(v.to_string()))?,
    };
    let Some(Value::Table(tabla_colores)) = tabla.get("colores") else {
        return Err(Problema::SinColores);
    };
    let mut colores = [0u32; 14];
    for (i, clave) in CLAVES.iter().enumerate() {
        colores[i] = match tabla_colores.get(*clave) {
            Some(v) => v.as_str().and_then(color).ok_or(Problema::Color(clave))?,
            None if i < OBLIGATORIOS => return Err(Problema::FaltaColor(clave)),
            None => por_defecto(i, &colores),
        };
    }
    let fondo = match tabla.get("fondo") {
        None => None,
        Some(Value::String(s)) if s.trim().is_empty() => None,
        Some(v) => Some(v.as_str().unwrap_or_default().trim().to_owned()),
    };
    Ok(Leido {
        id,
        nombre,
        autor,
        ajolote,
        colores,
        fondo,
    })
}

/// Valor de un color opcional (`i` ≥ [`OBLIGATORIOS`]) que falta: el texto apagado sale del
/// secundario hacia el fondo; los de estado son los de Azulejo.
fn por_defecto(i: usize, colores: &[u32; 14]) -> u32 {
    match CLAVES[i] {
        "text_disabled" => mezclar(colores[8], colores[0], 0.45),
        "success" => 0x3DD68C,
        "warn" => 0xF0B35A,
        "danger" => 0xFF6161,
        _ => 0x7DA7FF,
    }
}

/// Mezcla en RGB: `t = 0` da `a`, `t = 1` da `b`.
fn mezclar(a: u32, b: u32, t: f32) -> u32 {
    let canal = |d: u32| {
        let (x, y) = (((a >> d) & 0xFF) as f32, ((b >> d) & 0xFF) as f32);
        ((x + (y - x) * t).round().clamp(0.0, 255.0) as u32) << d
    };
    canal(16) | canal(8) | canal(0)
}

/// `#RRGGBB` o `RRGGBB`. Extra: y las demás formas de [`super::color::leer`] (`rgb(…)`,
/// `hsl(…)`, nombres de CSS…).
fn color(s: &str) -> Option<u32> {
    super::color::leer(s)
}

/// Extra: el `ajolote` de un tema: uno de [`AJOLOTES`], [`AJOLOTE_ACENTO`] (o `accent`) o
/// cualquier color, que queda como `#rrggbb`.
pub fn ajolote_de(pedido: &str) -> Option<&'static str> {
    let p = pedido.trim();
    if let Some(a) = AJOLOTES.iter().find(|a| a.eq_ignore_ascii_case(p)) {
        return Some(a);
    }
    if p.eq_ignore_ascii_case(AJOLOTE_ACENTO) || p.eq_ignore_ascii_case("accent") {
        return Some(AJOLOTE_ACENTO);
    }
    super::color::leer(p).map(|c| fijo(format!("#{c:06x}")))
}

fn id_valido(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_ID
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// Texto de hasta [`MAX_TEXTO`] caracteres, sin espacios a los lados ni caracteres de control.
fn texto_corto(v: Option<&toml::Value>) -> Option<String> {
    let s: String = v?
        .as_str()?
        .trim()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    (s.chars().count() <= MAX_TEXTO).then_some(s)
}

/// Pares de colores que se leen mal (solo se avisa en el registro: el tema carga igual).
fn contrastes_bajos(c: &[u32; 14]) -> Vec<(&'static str, &'static str, f64)> {
    CONTRASTES
        .into_iter()
        .map(|(a, b, minimo)| (CLAVES[a], CLAVES[b], contraste(c[a], c[b]), minimo))
        .filter(|&(_, _, valor, minimo)| valor < minimo)
        .map(|(a, b, valor, _)| (a, b, valor))
        .collect()
}

/// Comprueba la imagen de fondo `nombre`, que va junto a los `.toml` en `carpeta`.
pub fn comprobar_fondo(carpeta: &Path, nombre: &str) -> Result<PathBuf, Fondo> {
    let relativa = Path::new(nombre);
    let mut partes = relativa.components();
    if !matches!(
        (partes.next(), partes.next()),
        (Some(Component::Normal(_)), None)
    ) {
        return Err(Fondo::Ruta);
    }
    let extension = relativa
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    let png = match extension.as_deref() {
        Some("png") => true,
        Some("jpg" | "jpeg") => false,
        _ => return Err(Fondo::Tipo),
    };
    let ruta = carpeta.join(relativa);
    let datos = fs::metadata(&ruta).map_err(|_| Fondo::NoExiste)?;
    if !datos.is_file() {
        return Err(Fondo::NoExiste);
    }
    if datos.len() > MAX_FONDO {
        return Err(Fondo::Grande);
    }
    let mut archivo = BufReader::new(File::open(&ruta).map_err(|_| Fondo::NoExiste)?);
    let medidas = if png {
        medidas_png(&mut archivo)
    } else {
        medidas_jpeg(&mut archivo)
    };
    comprobar_medidas(medidas.ok_or(Fondo::Tipo)?)?;
    Ok(ruta)
}

fn comprobar_medidas((ancho, alto): (u32, u32)) -> Result<(), Fondo> {
    if ancho == 0
        || alto == 0
        || ancho > MAX_LADO
        || alto > MAX_LADO
        || u64::from(ancho) * u64::from(alto) > MAX_PIXELES
    {
        return Err(Fondo::Medidas);
    }
    Ok(())
}

/// Extra (extensiones): las mismas comprobaciones que [`comprobar_fondo`] (tipo por la extensión
/// de `nombre` y por el contenido, tamaño y medidas) con la imagen ya en memoria.
pub fn comprobar_bytes(nombre: &str, bytes: &[u8]) -> Result<(), Fondo> {
    let png = match Path::new(nombre)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("png") => true,
        Some("jpg" | "jpeg") => false,
        _ => return Err(Fondo::Tipo),
    };
    if bytes.len() as u64 > MAX_FONDO {
        return Err(Fondo::Grande);
    }
    let medidas = if png {
        medidas_png(&mut &bytes[..])
    } else {
        medidas_jpeg(&mut io::Cursor::new(bytes))
    };
    comprobar_medidas(medidas.ok_or(Fondo::Tipo)?)
}

/// Ancho y alto de un PNG (de su cabecera IHDR).
fn medidas_png(r: &mut impl Read) -> Option<(u32, u32)> {
    let mut c = [0u8; 24];
    r.read_exact(&mut c).ok()?;
    if &c[..8] != b"\x89PNG\r\n\x1a\n" || &c[12..16] != b"IHDR" {
        return None;
    }
    let n = |i: usize| u32::from_be_bytes([c[i], c[i + 1], c[i + 2], c[i + 3]]);
    Some((n(16), n(20)))
}

/// Ancho y alto de un JPEG (del primer marcador SOF).
fn medidas_jpeg(r: &mut (impl Read + Seek)) -> Option<(u32, u32)> {
    let mut b = [0u8; 2];
    r.read_exact(&mut b).ok()?;
    if b != [0xFF, 0xD8] {
        return None;
    }
    loop {
        let mut m = [0u8; 1];
        r.read_exact(&mut m).ok()?;
        if m[0] != 0xFF {
            return None;
        }
        // Puede haber varios 0xFF de relleno antes del código.
        while m[0] == 0xFF {
            r.read_exact(&mut m).ok()?;
        }
        match m[0] {
            // Sin datos detrás.
            0x01 | 0xD0..=0xD8 => continue,
            // Fin de la imagen o comienzo de los datos, sin SOF antes.
            0xD9 | 0xDA => return None,
            _ => {}
        }
        r.read_exact(&mut b).ok()?;
        let largo = u16::from_be_bytes(b);
        if largo < 2 {
            return None;
        }
        // SOF0…SOF15 menos DHT (C4), JPG (C8) y DAC (CC).
        if matches!(m[0], 0xC0..=0xCF) && !matches!(m[0], 0xC4 | 0xC8 | 0xCC) {
            let mut d = [0u8; 5];
            r.read_exact(&mut d).ok()?;
            let alto = u16::from_be_bytes([d[1], d[2]]);
            let ancho = u16::from_be_bytes([d[3], d[4]]);
            return Some((u32::from(ancho), u32::from(alto)));
        }
        r.seek(SeekFrom::Current(i64::from(largo) - 2)).ok()?;
    }
}

/// Texto que vive hasta que se cierra la app (los temas se cargan al arrancar y al exportar
/// uno a la carpeta, así que son pocos).
fn fijo(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn ruta_fija(p: PathBuf) -> &'static Path {
    Box::leak(p.into_boxed_path())
}

impl Leido {
    /// El tema listo para usar, leído de `archivo` y con el `fondo` ya comprobado.
    fn fijar(self, archivo: PathBuf, fondo: Option<PathBuf>) -> &'static Tema {
        let id = self.id.clone();
        self.fijar_como(id, archivo, fondo, None)
    }

    /// Extra (extensiones): el tema de la extensión `extension`, con el id `<extensión>:<tema>`
    /// y, si el `.toml` no dice autor, `autor` (el del manifiesto).
    pub fn fijar_de_extension(
        mut self,
        extension: &str,
        autor: &str,
        archivo: PathBuf,
        fondo: Option<PathBuf>,
    ) -> &'static Tema {
        let id = format!("{extension}:{}", self.id);
        if self.autor.is_empty() {
            self.autor = autor.chars().take(MAX_TEXTO).collect();
        }
        self.fijar_como(id, archivo, fondo, Some(fijo(extension.to_owned())))
    }

    fn fijar_como(
        self,
        id: String,
        archivo: PathBuf,
        fondo: Option<PathBuf>,
        extension: Option<&'static str>,
    ) -> &'static Tema {
        let c = self.colores;
        Box::leak(Box::new(Tema {
            id: fijo(id),
            nombre: fijo(self.nombre),
            bg: c[0],
            sidebar: c[1],
            surface: c[2],
            surface2: c[3],
            accent: c[4],
            accent_text: c[5],
            accent_soft: c[6],
            text_primary: c[7],
            text_secondary: c[8],
            text_disabled: c[9],
            success: c[10],
            warn: c[11],
            danger: c[12],
            info: c[13],
            ajolote: self.ajolote,
            comunidad: Some(Comunidad {
                autor: fijo(self.autor),
                archivo: ruta_fija(archivo),
                fondo: fondo.map(ruta_fija),
                extension,
            }),
        }))
    }
}

/// Los colores de un tema en el orden de [`CLAVES`].
pub fn colores_de(t: &Tema) -> [u32; 14] {
    [
        t.bg,
        t.sidebar,
        t.surface,
        t.surface2,
        t.accent,
        t.accent_text,
        t.accent_soft,
        t.text_primary,
        t.text_secondary,
        t.text_disabled,
        t.success,
        t.warn,
        t.danger,
        t.info,
    ]
}

/// Un id válido sacado de `texto` (p. ej. el nombre de un archivo): minúsculas, números, `_`
/// y `-`; lo demás pasa a `_`.
pub fn id_desde(texto: &str) -> String {
    let id: String = texto
        .chars()
        .map(|c| c.to_ascii_lowercase())
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(MAX_ID)
        .collect();
    let id = id.trim_matches(|c| c == '_' || c == '-');
    if id.is_empty() {
        "tema".to_owned()
    } else {
        id.to_owned()
    }
}

/// [`id_desde`] `base`, con `_2`, `_3`… si ya lo usa un tema integrado o uno de la comunidad
/// que no se lea de `destino` (ese archivo se va a reemplazar).
fn id_libre(base: &str, destino: &Path) -> String {
    let base = id_desde(base);
    let ocupado = |id: &str| {
        TEMAS.iter().any(|t| t.id == id)
            || super::de_la_comunidad().iter().any(|t| {
                t.id == id
                    && !t
                        .comunidad
                        .as_ref()
                        .is_some_and(|c| mismo_archivo(c.archivo, destino))
            })
    };
    if !ocupado(&base) {
        return base;
    }
    (2..)
        .map(|n| {
            let sufijo = format!("_{n}");
            let corte = base.len().min(MAX_ID - sufijo.len());
            format!("{}{sufijo}", &base[..corte])
        })
        .find(|id| !ocupado(id))
        .unwrap_or(base)
}

fn mismo_archivo(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

/// El tema como `.toml` de la comunidad, con otros `id`, `nombre` y `autor`.
pub fn a_toml(t: &Tema, id: &str, nombre: &str, autor: &str, fondo: Option<&str>) -> String {
    a_toml_con(&colores_de(t), t.ajolote, id, nombre, autor, fondo)
}

/// Como [`a_toml`], con los colores (en el orden de [`CLAVES`]) y el ajolote sueltos.
fn a_toml_con(
    colores: &[u32; 14],
    ajolote: &str,
    id: &str,
    nombre: &str,
    autor: &str,
    fondo: Option<&str>,
) -> String {
    let texto = |s: &str| toml::Value::String(s.to_owned()).to_string();
    let mut s = String::from(
        "# Tema de color de Axolot: va en la carpeta de temas (Ajustes > Extras > Apariencia).\n\
         # Axolot color theme: put it in the themes folder (Settings > Extras > Appearance).\n",
    );
    let _ = writeln!(s, "formato = {FORMATO}");
    let _ = writeln!(s, "id = {}", texto(id));
    let _ = writeln!(s, "nombre = {}", texto(nombre));
    let _ = writeln!(s, "autor = {}", texto(autor));
    let _ = writeln!(s, "ajolote = {}", texto(ajolote));
    if let Some(f) = fondo {
        let _ = writeln!(s, "fondo = {}", texto(f));
    }
    s.push_str("\n[colores]\n");
    for (clave, valor) in CLAVES.iter().zip(colores.iter().copied()) {
        let _ = writeln!(s, "{clave} = \"#{valor:06X}\"");
    }
    s
}

/// Guarda `tema` en `ruta` (con extensión `.toml`) para compartirlo o editarlo, con el nombre
/// visible `nombre`. El id sale del nombre del archivo (cambiado si ya es de otro tema). Si el
/// tema trae fondo, la imagen se copia al lado con el mismo nombre que el `.toml`. Devuelve la
/// ruta final.
pub fn exportar(tema: &Tema, ruta: &Path, nombre: &str) -> io::Result<PathBuf> {
    let mut ruta = ruta.to_path_buf();
    if !ruta
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("toml"))
    {
        ruta.set_extension("toml");
    }
    let base = ruta
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let id = id_libre(&base, &ruta);
    let autor = tema.comunidad.as_ref().map_or("", |c| c.autor);
    let fondo = match tema.comunidad.as_ref().and_then(|c| c.fondo) {
        Some(origen) => {
            let extension = origen
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_else(|| "png".to_owned());
            let nombre_fondo = format!("{base}.{extension}");
            let destino = ruta.with_file_name(&nombre_fondo);
            if !mismo_archivo(origen, &destino) {
                fs::copy(origen, &destino)?;
            }
            Some(nombre_fondo)
        }
        None => None,
    };
    let nombre: String = nombre.chars().take(MAX_TEXTO).collect();
    fs::write(
        &ruta,
        a_toml(tema, &id, nombre.trim(), autor, fondo.as_deref()),
    )?;
    Ok(ruta)
}

/// Extra (editor de paletas): un tema hecho o cambiado en Ajustes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Editado {
    pub nombre: String,
    /// Como `ajolote` en el `.toml` (ver [`ajolote_de`]).
    pub ajolote: String,
    /// En el orden de [`CLAVES`].
    pub colores: [u32; 14],
}

/// Extra: ¿`t` es un tema de la carpeta `carpeta` (no de una extensión)? Esos se pueden
/// cambiar en el editor; con los demás, el editor hace uno nuevo.
pub fn es_de_la_carpeta(t: &Tema, carpeta: &Path) -> bool {
    t.comunidad.as_ref().is_some_and(|c| {
        c.extension.is_none() && c.archivo.parent().is_some_and(|p| mismo_archivo(p, carpeta))
    })
}

/// Extra (editor de paletas): guarda `e` en `carpeta`. Si `base` es de esa carpeta, se cambia
/// su archivo (mismo id, autor y fondo); si no, va a un archivo nuevo con un id libre sacado del
/// nombre (y si `base` trae fondo, la imagen se copia al lado). Devuelve el id.
pub fn guardar_editado(e: &Editado, base: &Tema, carpeta: &Path) -> io::Result<String> {
    let nombre: String = e.nombre.trim().chars().take(MAX_TEXTO).collect();
    if nombre.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "empty theme name"));
    }
    let ajolote = ajolote_de(&e.ajolote).unwrap_or(AJOLOTE_ACENTO);
    fs::create_dir_all(carpeta)?;
    let (ruta, id, autor, fondo) = match base.comunidad.as_ref() {
        Some(c) if es_de_la_carpeta(base, carpeta) => (
            c.archivo.to_path_buf(),
            base.id.to_owned(),
            c.autor.to_owned(),
            c.fondo
                .and_then(Path::file_name)
                .map(|n| n.to_string_lossy().into_owned()),
        ),
        _ => {
            let id = id_nuevo(&nombre, carpeta);
            let fondo = match base.comunidad.as_ref().and_then(|c| c.fondo) {
                Some(origen) => {
                    let extension = origen
                        .extension()
                        .map(|x| x.to_string_lossy().to_ascii_lowercase())
                        .unwrap_or_else(|| "png".to_owned());
                    let nombre_fondo = format!("{id}.{extension}");
                    fs::copy(origen, carpeta.join(&nombre_fondo))?;
                    Some(nombre_fondo)
                }
                None => None,
            };
            (carpeta.join(format!("{id}.toml")), id, String::new(), fondo)
        }
    };
    let texto = a_toml_con(&e.colores, ajolote, &id, &nombre, &autor, fondo.as_deref());
    // Primero a un temporal (`.tmp`, que no se lee como tema): nunca queda un `.toml` a medias.
    let temporal = ruta.with_extension("toml.tmp");
    fs::write(&temporal, texto)?;
    fs::rename(&temporal, &ruta)?;
    Ok(id)
}

/// Un id para un tema nuevo sacado de `nombre`, que no use ningún tema ni ningún archivo de
/// `carpeta`.
fn id_nuevo(nombre: &str, carpeta: &Path) -> String {
    let base = id_desde(nombre);
    let libre = |id: &str| {
        !TEMAS.iter().any(|t| t.id == id)
            && !super::de_la_comunidad().iter().any(|t| t.id == id)
            && !carpeta.join(format!("{id}.toml")).exists()
    };
    if libre(&base) {
        return base;
    }
    (2..10_000)
        .map(|n| {
            let sufijo = format!("_{n}");
            let corte = base.len().min(MAX_ID - sufijo.len());
            format!("{}{sufijo}", &base[..corte])
        })
        .find(|id| libre(id))
        .unwrap_or(base)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Extra: el ajolote de un tema puede ser uno de los de siempre, el del acento o cualquier
    /// color; y los colores, de cualquier forma que entienda `color::leer`.
    #[test]
    fn ajolote_libre_y_colores_de_muchas_formas() {
        assert_eq!(ajolote_de(" Jade "), Some("jade"));
        assert_eq!(ajolote_de("ACENTO"), Some(AJOLOTE_ACENTO));
        assert_eq!(ajolote_de("accent"), Some(AJOLOTE_ACENTO));
        assert_eq!(ajolote_de("#FF8800"), Some("#ff8800"));
        assert_eq!(ajolote_de("hsl(32 100% 50%)"), Some("#ff8800"));
        assert_eq!(ajolote_de("verde"), None);
        let l = leer(&format!(
            "ajolote = \"orange\"\n{}",
            MINIMO.replace("accent = \"#CD1F6B\"", "accent = \"rgb(205 31 107)\"")
        ))
        .unwrap();
        assert_eq!(l.ajolote, "#ffa500");
        assert_eq!(l.colores[4], 0xCD1F6B);
        // Al guardarlo queda en hex.
        assert!(a_toml_con(&l.colores, l.ajolote, "x", "X", "", None)
            .contains("accent = \"#CD1F6B\"\n"));
    }

    /// Extra (editor de paletas): uno nuevo va a un archivo con un id libre; uno de la carpeta se
    /// cambia en su lugar, con su id, autor y fondo.
    #[test]
    fn guardar_lo_editado() {
        let carpeta = carpeta_temporal("editado");
        let vice = super::super::buscar("vice");
        let mut e = Editado {
            nombre: "  Mi Vice  ".into(),
            ajolote: "acento".into(),
            colores: colores_de(vice),
        };
        e.colores[4] = 0x00AA55;
        let id = guardar_editado(&e, vice, &carpeta).unwrap();
        assert_eq!(id, "mi_vice");
        let texto = fs::read_to_string(carpeta.join("mi_vice.toml")).unwrap();
        let l = leer(&texto).unwrap();
        assert_eq!((l.nombre.as_str(), l.ajolote, l.colores[4]), ("Mi Vice", "acento", 0x00AA55));
        // Otro con el mismo nombre no pisa el primero.
        assert_eq!(guardar_editado(&e, vice, &carpeta).unwrap(), "mi_vice_2");
        // Uno que es de la carpeta se cambia en su lugar.
        let propio: &'static Tema = Box::leak(Box::new(Tema {
            id: "mio",
            nombre: "Mío",
            comunidad: Some(Comunidad {
                autor: "Ana",
                archivo: ruta_fija(carpeta.join("mio.toml")),
                fondo: Some(ruta_fija(carpeta.join("mio.png"))),
                extension: None,
            }),
            ..*vice
        }));
        fs::write(carpeta.join("mio.toml"), "viejo").unwrap();
        assert!(es_de_la_carpeta(propio, &carpeta));
        assert!(!es_de_la_carpeta(vice, &carpeta));
        e.nombre = "Mío cambiado".into();
        e.ajolote = "#123456".into();
        assert_eq!(guardar_editado(&e, propio, &carpeta).unwrap(), "mio");
        let l = leer(&fs::read_to_string(carpeta.join("mio.toml")).unwrap()).unwrap();
        assert_eq!(
            (l.id.as_str(), l.nombre.as_str(), l.autor.as_str(), l.ajolote, l.fondo.as_deref()),
            ("mio", "Mío cambiado", "Ana", "#123456", Some("mio.png"))
        );
        assert!(!carpeta.join("mio.toml.tmp").exists());
        e.nombre = "   ".into();
        assert!(guardar_editado(&e, vice, &carpeta).is_err());
        let _ = fs::remove_dir_all(&carpeta);
    }

    /// Carpeta temporal propia de cada prueba.
    fn carpeta_temporal(nombre: &str) -> PathBuf {
        let c = std::env::temp_dir().join(format!("axolot-temas-{}-{nombre}", std::process::id()));
        let _ = fs::remove_dir_all(&c);
        fs::create_dir_all(&c).unwrap();
        c
    }

    const MINIMO: &str = r##"
formato = 1
id = "prueba"
nombre = "Prueba"

[colores]
bg = "#0D0A1F"
sidebar = "#08061A"
surface = "#161130"
surface2 = "#211947"
accent = "#CD1F6B"
accent_text = "#F3EEFF"
accent_soft = "#FF8CC0"
text_primary = "#F3EEFF"
text_secondary = "B6A9D6"
"##;

    #[test]
    fn lee_el_minimo_con_valores_por_defecto() {
        let l = leer(MINIMO).unwrap();
        assert_eq!(l.id, "prueba");
        assert_eq!(l.nombre, "Prueba");
        assert_eq!(l.autor, "");
        assert_eq!(l.ajolote, "rosa");
        assert_eq!(l.fondo, None);
        assert_eq!(l.colores[0], 0x0D0A1F);
        assert_eq!(l.colores[8], 0xB6A9D6);
        assert_eq!(l.colores[9], mezclar(0xB6A9D6, 0x0D0A1F, 0.45));
        assert_eq!(&l.colores[10..], &[0x3DD68C, 0xF0B35A, 0xFF6161, 0x7DA7FF]);
    }

    #[test]
    fn ignora_claves_desconocidas_y_el_bom() {
        let texto = format!("\u{feff}otra = 3\n{MINIMO}futuro = \"#000000\"\n[extra]\nx = 1\n");
        assert_eq!(leer(&texto).unwrap().id, "prueba");
    }

    #[test]
    fn rechaza_lo_invalido() {
        let caso = |texto: &str| leer(texto).unwrap_err();
        assert!(matches!(
            caso(&MINIMO.replace("formato = 1", "")),
            Problema::Formato
        ));
        assert!(matches!(
            caso(&MINIMO.replace("formato = 1", "formato = \"1\"")),
            Problema::Formato
        ));
        assert!(matches!(
            caso(&MINIMO.replace("formato = 1", "formato = 2")),
            Problema::FormatoNuevo(2)
        ));
        let largo = "x".repeat(33);
        for id in [
            "",
            "Mayus",
            "con espacio",
            "_empieza",
            "ñandú",
            largo.as_str(),
        ] {
            let t = MINIMO.replace("\"prueba\"", &format!("\"{id}\""));
            assert!(matches!(caso(&t), Problema::Id), "{id}");
        }
        assert!(matches!(
            caso(&MINIMO.replace("\"prueba\"", "\"vice\"")),
            Problema::IdIntegrado(id) if id == "vice"
        ));
        assert!(matches!(
            caso(&MINIMO.replace("nombre = \"Prueba\"", "nombre = \"  \"")),
            Problema::Nombre
        ));
        assert!(matches!(
            caso(&MINIMO.replace(
                "nombre = \"Prueba\"",
                &format!("nombre = \"{}\"", "a".repeat(41))
            )),
            Problema::Nombre
        ));
        assert!(matches!(
            caso(&format!("autor = 3\n{MINIMO}")),
            Problema::Autor
        ));
        let largo = format!("autor = \"{}\"\n{MINIMO}", "b".repeat(41));
        assert!(matches!(caso(&largo), Problema::Autor));
        assert!(matches!(
            caso(&MINIMO.replace("accent = \"#CD1F6B\"", "accent = \"#CD1F6\"")),
            Problema::Color("accent")
        ));
        assert!(matches!(
            caso(&MINIMO.replace("accent_text = \"#F3EEFF\"\n", "")),
            Problema::FaltaColor("accent_text")
        ));
        assert!(matches!(
            caso(&MINIMO.replace("[colores]", "[colors]")),
            Problema::SinColores
        ));
        assert!(matches!(
            caso(&format!("ajolote = \"verde\"\n{MINIMO}")),
            Problema::Ajolote(_)
        ));
        let Problema::Toml { linea, .. } = caso("formato = 1\nid = \"x\"\nnombre = \n") else {
            panic!("debía ser TOML mal escrito");
        };
        assert_eq!(linea, Some(3));
    }

    #[test]
    fn ajolote_y_fondo() {
        let l = leer(&format!(
            "ajolote = \"Jade\"\nfondo = \"cielo.png\"\n{MINIMO}"
        ))
        .unwrap();
        assert_eq!(l.ajolote, "jade");
        assert_eq!(l.fondo.as_deref(), Some("cielo.png"));
        let l = leer(&format!("fondo = \"\"\n{MINIMO}")).unwrap();
        assert_eq!(l.fondo, None);
        let l = leer(&format!("fondo = 3\n{MINIMO}")).unwrap();
        assert_eq!(l.fondo.as_deref(), Some(""));
    }

    /// Un PNG de `ancho × alto` (solo la cabecera, que es lo que se mira).
    fn png(ancho: u32, alto: u32) -> Vec<u8> {
        let mut v = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        v.extend(ancho.to_be_bytes());
        v.extend(alto.to_be_bytes());
        v.extend([8, 6, 0, 0, 0]);
        v
    }

    /// Un JPEG de `ancho × alto` con un APP0 antes del SOF0 (solo los marcadores).
    fn jpeg(ancho: u16, alto: u16) -> Vec<u8> {
        let mut v = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x06, b'J', b'F', b'I', b'F'];
        v.extend([0xFF, 0xFF, 0xC0, 0x00, 0x11, 0x08]);
        v.extend(alto.to_be_bytes());
        v.extend(ancho.to_be_bytes());
        v.extend([0x03; 12]);
        v
    }

    #[test]
    fn medidas_de_las_imagenes() {
        assert_eq!(medidas_png(&mut &png(1920, 1080)[..]), Some((1920, 1080)));
        assert_eq!(medidas_png(&mut &jpeg(1, 1)[..]), None);
        let j = jpeg(2560, 1440);
        assert_eq!(medidas_jpeg(&mut io::Cursor::new(j)), Some((2560, 1440)));
        assert_eq!(medidas_jpeg(&mut io::Cursor::new(png(1, 1))), None);
        assert_eq!(
            medidas_jpeg(&mut io::Cursor::new(vec![0xFF, 0xD8, 0xFF, 0xD9])),
            None
        );
    }

    #[test]
    fn comprueba_el_fondo() {
        let c = carpeta_temporal("fondo");
        fs::write(c.join("bien.png"), png(3840, 2160)).unwrap();
        fs::write(c.join("bien.JPG"), jpeg(1920, 1080)).unwrap();
        fs::write(c.join("enorme.png"), png(4000, 3000)).unwrap();
        fs::write(c.join("mentira.png"), jpeg(10, 10)).unwrap();
        fs::write(c.join("vacio.png"), png(0, 10)).unwrap();
        fs::write(c.join("x.gif"), b"GIF89a").unwrap();
        assert_eq!(comprobar_fondo(&c, "bien.png"), Ok(c.join("bien.png")));
        assert_eq!(comprobar_fondo(&c, "bien.JPG"), Ok(c.join("bien.JPG")));
        assert_eq!(comprobar_fondo(&c, "enorme.png"), Err(Fondo::Medidas));
        assert_eq!(comprobar_fondo(&c, "vacio.png"), Err(Fondo::Medidas));
        assert_eq!(comprobar_fondo(&c, "mentira.png"), Err(Fondo::Tipo));
        assert_eq!(comprobar_fondo(&c, "x.gif"), Err(Fondo::Tipo));
        assert_eq!(comprobar_fondo(&c, "falta.png"), Err(Fondo::NoExiste));
        for mala in [
            "",
            "../bien.png",
            "sub/bien.png",
            "sub\\bien.png",
            "C:bien.png",
            "/bien.png",
        ] {
            let r = comprobar_fondo(&c, mala);
            assert!(
                matches!(r, Err(Fondo::Ruta) | Err(Fondo::NoExiste)),
                "{mala}: {r:?}"
            );
        }
        assert_eq!(comprobar_fondo(&c, "../bien.png"), Err(Fondo::Ruta));
        let _ = fs::remove_dir_all(&c);
    }

    /// Extra (extensiones): lo mismo con la imagen en memoria.
    #[test]
    fn comprueba_el_fondo_en_memoria() {
        assert_eq!(comprobar_bytes("a.png", &png(3840, 2160)), Ok(()));
        assert_eq!(comprobar_bytes("a.JPEG", &jpeg(1920, 1080)), Ok(()));
        assert_eq!(comprobar_bytes("a.png", &png(4000, 3000)), Err(Fondo::Medidas));
        assert_eq!(comprobar_bytes("a.png", &jpeg(10, 10)), Err(Fondo::Tipo));
        assert_eq!(comprobar_bytes("a.png", b"MZ\x90\0"), Err(Fondo::Tipo));
        assert_eq!(comprobar_bytes("a.gif", &png(10, 10)), Err(Fondo::Tipo));
        let mut grande = png(10, 10);
        grande.resize(MAX_FONDO as usize + 1, 0);
        assert_eq!(comprobar_bytes("a.png", &grande), Err(Fondo::Grande));
    }

    #[test]
    fn un_tema_de_una_extension_lleva_su_id_delante() {
        let t = leer(MINIMO).unwrap().fijar_de_extension(
            "mi-ext",
            "Autora",
            PathBuf::from("prueba.toml"),
            None,
        );
        assert_eq!(t.id, "mi-ext:prueba");
        let c = t.comunidad.as_ref().unwrap();
        assert_eq!((c.autor, c.extension), ("Autora", Some("mi-ext")));
        // Los de la carpeta de temas no tienen extensión.
        let t = leer(MINIMO).unwrap().fijar(PathBuf::from("prueba.toml"), None);
        assert_eq!((t.id, t.comunidad.as_ref().unwrap().extension), ("prueba", None));
    }

    #[test]
    fn lee_la_carpeta() {
        let c = carpeta_temporal("carpeta");
        fs::write(c.join("a.toml"), MINIMO).unwrap();
        // Mismo id que a.toml.
        fs::write(c.join("b.toml"), MINIMO).unwrap();
        fs::write(
            c.join("c.toml"),
            format!(
                "fondo = \"falta.png\"\n{}",
                MINIMO.replace("\"prueba\"", "\"otro\"")
            ),
        )
        .unwrap();
        fs::write(c.join("d.TOML"), "formato = 1\nesto no es toml").unwrap();
        fs::write(
            c.join("e.toml"),
            MINIMO.replace("\"prueba\"", "\"azulejo\""),
        )
        .unwrap();
        fs::write(
            c.join("f.toml"),
            format!(
                "fondo = \"f.png\"\n{}",
                MINIMO.replace("\"prueba\"", "\"con-fondo\"")
            ),
        )
        .unwrap();
        fs::write(c.join("f.png"), png(1280, 720)).unwrap();
        fs::write(c.join("g.toml"), "x".repeat(MAX_ARCHIVO as usize + 1)).unwrap();
        fs::write(c.join("notas.txt"), "no es un tema").unwrap();
        fs::create_dir_all(c.join("carpeta.toml")).unwrap();

        let (temas, informe) = leer_carpeta(&c);
        let ids: Vec<_> = temas.iter().map(|t| t.id).collect();
        assert_eq!(ids, ["prueba", "otro", "con-fondo"]);
        assert_eq!(informe.cargados, 3);
        let avisos: Vec<_> = informe
            .avisos
            .iter()
            .map(|a| (a.archivo.as_str(), a.problema.descarta()))
            .collect();
        assert_eq!(
            avisos,
            [
                ("b.toml", true),
                ("c.toml", false),
                ("d.TOML", true),
                ("e.toml", true),
                ("g.toml", true),
            ]
        );
        assert!(matches!(
            informe.avisos[0].problema,
            Problema::IdRepetido(_)
        ));
        assert!(matches!(
            informe.avisos[1].problema,
            Problema::Fondo(Fondo::NoExiste)
        ));
        assert!(matches!(informe.avisos[4].problema, Problema::Grande));
        let com = temas[2].comunidad.as_ref().unwrap();
        assert_eq!(com.fondo, Some(c.join("f.png").as_path()));
        assert_eq!(com.archivo, c.join("f.toml").as_path());
        assert!(temas[1].comunidad.as_ref().unwrap().fondo.is_none());

        // Sin carpeta no pasa nada.
        let (temas, informe) = leer_carpeta(&c.join("no-existe"));
        assert!(temas.is_empty() && informe.avisos.is_empty());
        let _ = fs::remove_dir_all(&c);
    }

    #[test]
    fn exportar_y_volver_a_leer() {
        for t in TEMAS {
            let texto = a_toml(t, "copia", "Copia «de» \"prueba\"", "Alguien", None);
            let l = leer(&texto).unwrap_or_else(|e| panic!("{}: {e}\n{texto}", t.id));
            assert_eq!(l.colores, colores_de(t), "{}", t.id);
            assert_eq!(l.ajolote, t.ajolote);
            assert_eq!(l.nombre, "Copia «de» \"prueba\"");
            assert_eq!(l.autor, "Alguien");
        }
        let c = carpeta_temporal("exportar");
        let vice = super::super::buscar("vice");
        // Un nombre de integrado cambia; la extensión se pone sola.
        let r = exportar(vice, &c.join("Vice"), "Vice (copia)").unwrap();
        assert_eq!(r, c.join("Vice.toml"));
        let l = leer(&fs::read_to_string(&r).unwrap()).unwrap();
        assert_eq!(
            (l.id.as_str(), l.nombre.as_str()),
            ("vice_2", "Vice (copia)")
        );
        let r = exportar(vice, &c.join("Mi tema!.txt"), "Mío").unwrap();
        assert_eq!(r, c.join("Mi tema!.toml"));
        assert_eq!(
            leer(&fs::read_to_string(&r).unwrap()).unwrap().id,
            "mi_tema"
        );
        let _ = fs::remove_dir_all(&c);
    }

    #[test]
    fn ids_desde_texto() {
        assert_eq!(id_desde("Mi Tema"), "mi_tema");
        assert_eq!(id_desde("__ñu--"), "u");
        assert_eq!(id_desde("¡!"), "tema");
        assert_eq!(id_desde(&"a".repeat(50)).len(), MAX_ID);
        assert!(id_valido(&id_desde("Ciudad-Nocturna 2")));
    }

    /// El ejemplo completo de la documentación carga y se lee bien.
    #[test]
    fn el_ejemplo_de_la_documentacion_carga() {
        for doc in [
            include_str!("../../../../docs/TEMAS.md"),
            include_str!("../../../../docs/THEMES.md"),
        ] {
            let inicio = doc.find("```toml").expect("bloque toml") + "```toml".len();
            let fin = inicio + doc[inicio..].find("```").expect("fin del bloque");
            let l = leer(&doc[inicio..fin]).unwrap();
            assert!(l.fondo.is_some());
            assert!(contrastes_bajos(&l.colores).is_empty());
        }
    }
}
