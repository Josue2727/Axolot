//! Abrir y comprobar un paquete sin escribir nada en el disco. Lo que sale de aquí
//! ([`Paquete`]) ya está leído entero en memoria y comprobado: instalarlo es escribir esos bytes
//! (ver [`crate::instalar`]), así que el archivo no puede cambiar entre el diálogo y la
//! instalación.
//!
//! Qué puede llevar un paquete (todo lo demás se rechaza):
//!
//! | Ruta | Qué es |
//! |---|---|
//! | `extension.toml` | El manifiesto (obligatorio) |
//! | `icono.png` | Ícono de la lista (opcional) |
//! | `*.txt`, `*.md`, `LICENSE`, `README`… | Textos (licencia, léeme) |
//! | `temas/*.toml` y sus imágenes `temas/*.png|jpg|jpeg` | Temas de color, en el formato de siempre |
//! | `fondos/*.png|jpg|jpeg` | Fondos de Inicio declarados en `[[fondos]]` |
//! | `locales/<idioma>.toml` | Traducciones de los textos de la extensión |
//! | `extension.wasm` | El código: un componente del mundo WIT de la app (ver [`crate::codigo`]) |
//!
//! Un `.cwasm` (código ya compilado para una máquina) nunca se acepta: la app compila el
//! `extension.wasm` ella misma y guarda lo compilado en su propia caché.
//!
//! Si el ZIP trae todo dentro de una sola carpeta (lo que pasa al comprimir la carpeta entera),
//! esa carpeta se quita. Lo que agregan macOS y Windows (`__MACOSX/`, `.DS_Store`, `Thumbs.db`,
//! `desktop.ini`) se ignora.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io;
use std::path::Path;

use chiaki_settings::temas::comunidad;

use crate::codigo::{self, ErrorCodigo, InfoCodigo};
use crate::manifiesto::{self, Capacidad, ErrorManifiesto, Incompatible, Manifiesto};
use crate::marca;
use crate::textos::{self, ErrorTextos, Textos};
use crate::zip::{ErrorZip, Zip};

/// Tamaño máximo del archivo del paquete.
pub const MAX_PAQUETE: u64 = 64 * 1024 * 1024;
/// Suma máxima de lo que trae sin comprimir.
pub const MAX_TOTAL: u64 = 64 * 1024 * 1024;
/// Entradas máximas del ZIP (carpetas incluidas).
pub const MAX_ARCHIVOS: usize = 200;
/// Tamaño máximo de un `.toml` (el manifiesto, un tema o un idioma): el de los temas.
pub const MAX_TOML: u64 = comunidad::MAX_ARCHIVO;
/// Tamaño máximo de un texto (`LICENSE`, `README.md`…).
pub const MAX_TEXTO: u64 = 256 * 1024;
/// Tamaño máximo del ícono.
pub const MAX_ICONO: u64 = 512 * 1024;
/// Cuántos temas puede traer.
pub const MAX_TEMAS: usize = 20;
/// Largo máximo de cada parte de una ruta.
pub const MAX_COMPONENTE: usize = 64;

/// Textos sin extensión que se aceptan en la raíz (sin distinguir mayúsculas).
const TEXTOS_SIN_EXTENSION: [&str; 5] = ["LICENSE", "COPYING", "NOTICE", "README", "AUTHORS"];
/// Extensiones que existen en un paquete (en su sitio). Las demás, nunca.
const PERMITIDAS: [&str; 7] = ["toml", "png", "jpg", "jpeg", "txt", "md", "wasm"];

/// Por qué no se pudo usar un paquete (o una extensión instalada). El texto (`Display`) es para
/// el registro, en inglés; la app traduce cada caso.
#[derive(Debug)]
pub enum Problema {
    /// No se pudo leer el archivo.
    Leer(io::Error),
    /// El archivo pasa de [`MAX_PAQUETE`].
    PaqueteGrande,
    /// No es un ZIP, usa algo que no se admite o está dañado.
    Zip(ErrorZip),
    /// Más de [`MAX_ARCHIVOS`] entradas.
    DemasiadosArchivos,
    /// Sin comprimir pasa de [`MAX_TOTAL`].
    DemasiadoGrande,
    /// Un archivo pasa de su límite.
    ArchivoGrande(String),
    /// Una ruta que podría salirse de la carpeta o que el sistema no admite (`..`, absoluta,
    /// unidad, `:`, nombres reservados de Windows, caracteres raros).
    RutaInsegura(String),
    /// Dos entradas con la misma ruta (sin distinguir mayúsculas).
    RutaRepetida(String),
    /// Un tipo permitido en un sitio donde no va (`temas/sub/a.toml`, `otra/a.png`…).
    RutaInesperada(String),
    /// Un tipo de archivo que nunca puede ir: ejecutables, librerías, scripts…
    TipoNoPermitido(String),
    /// Un texto que no es UTF-8 o una imagen que no es una imagen.
    ContenidoInvalido(String),
    /// Falta `extension.toml`.
    SinManifiesto,
    Manifiesto(ErrorManifiesto),
    Incompatible(Incompatible),
    /// Un tema no vale.
    Tema { archivo: String, problema: comunidad::Problema },
    /// Dos temas con el mismo id.
    TemaRepetido(String),
    /// Más de [`MAX_TEMAS`].
    DemasiadosTemas,
    /// La imagen de un tema no vale.
    FondoDeTema { archivo: String, problema: comunidad::Fondo },
    /// Un fondo de `[[fondos]]` no vale.
    Fondo { id: String, problema: comunidad::Fondo },
    /// Un archivo de idioma no vale.
    Idioma { archivo: String, problema: ErrorTextos },
    /// Más de [`textos::MAX_IDIOMAS`].
    DemasiadosIdiomas,
    /// Trae temas o fondos sin pedir esa capacidad.
    SinDeclarar(Capacidad),
    /// El manifiesto dice `mundo` pero no viene `extension.wasm`.
    FaltaCodigo,
    /// Trae `extension.wasm` pero el manifiesto no dice `mundo`.
    CodigoSinMundo,
    /// El código no vale.
    Codigo(ErrorCodigo),
    /// Ya está instalada una versión igual o más nueva (para actualizar hace falta una mayor).
    VersionNoNueva { instalada: String, nueva: String },
    /// Ya hay una extensión con ese id.
    YaInstalada(String),
    /// Ya hay [`crate::instalar::MAX_INSTALADAS`].
    DemasiadasInstaladas,
    /// No se pudo escribir o borrar en la carpeta de extensiones.
    Escribir(io::Error),
    /// No hay ninguna extensión instalada con ese id.
    NoInstalada(String),
    /// Falta el registro de la instalación o está dañado (no se instaló desde Axolot).
    SinRegistro,
    /// Un archivo instalado cambió o falta.
    Modificada(String),
}

impl fmt::Display for Problema {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Problema::Leer(e) => write!(f, "could not read the file: {e}"),
            Problema::PaqueteGrande => {
                write!(f, "the package is larger than {} MiB", MAX_PAQUETE >> 20)
            }
            Problema::Zip(e) => write!(f, "{e}"),
            Problema::DemasiadosArchivos => write!(f, "more than {MAX_ARCHIVOS} entries"),
            Problema::DemasiadoGrande => {
                write!(f, "more than {} MiB once uncompressed", MAX_TOTAL >> 20)
            }
            Problema::ArchivoGrande(r) => write!(f, "{r}: larger than allowed for its type"),
            Problema::RutaInsegura(r) => write!(f, "unsafe path `{r}`"),
            Problema::RutaRepetida(r) => write!(f, "`{r}` appears twice"),
            Problema::RutaInesperada(r) => write!(f, "`{r}` is not in an allowed place"),
            Problema::TipoNoPermitido(r) => write!(f, "file type not allowed: `{r}`"),
            Problema::ContenidoInvalido(r) => write!(f, "`{r}` is not what its name says"),
            Problema::SinManifiesto => write!(f, "missing {}", marca::MANIFIESTO),
            Problema::Manifiesto(e) => write!(f, "{}: {e}", marca::MANIFIESTO),
            Problema::Incompatible(i) => write!(f, "incompatible: {i}"),
            Problema::Tema { archivo, problema } => write!(f, "{archivo}: {problema}"),
            Problema::TemaRepetido(id) => write!(f, "two themes with id `{id}`"),
            Problema::DemasiadosTemas => write!(f, "more than {MAX_TEMAS} themes"),
            Problema::FondoDeTema { archivo, problema } => {
                write!(f, "{archivo}: background not usable: {problema}")
            }
            Problema::Fondo { id, problema } => write!(f, "background `{id}`: {problema}"),
            Problema::Idioma { archivo, problema } => write!(f, "{archivo}: {problema}"),
            Problema::DemasiadosIdiomas => {
                write!(f, "more than {} languages", textos::MAX_IDIOMAS)
            }
            Problema::SinDeclarar(c) => {
                write!(f, "brings {} without asking for that capability", c.id())
            }
            Problema::FaltaCodigo => write!(f, "`mundo` is set but {} is missing", codigo::ARCHIVO),
            Problema::CodigoSinMundo => {
                write!(f, "brings {} but {} has no `mundo`", codigo::ARCHIVO, marca::MANIFIESTO)
            }
            Problema::Codigo(e) => write!(f, "{e}"),
            Problema::VersionNoNueva { instalada, nueva } => {
                write!(f, "version {instalada} is installed; {nueva} is not newer")
            }
            Problema::YaInstalada(id) => write!(f, "`{id}` is already installed"),
            Problema::DemasiadasInstaladas => write!(
                f,
                "already {} extensions installed",
                crate::instalar::MAX_INSTALADAS
            ),
            Problema::Escribir(e) => write!(f, "could not write the extensions folder: {e}"),
            Problema::NoInstalada(id) => write!(f, "`{id}` is not installed"),
            Problema::SinRegistro => write!(f, "missing or damaged install record"),
            Problema::Modificada(r) => write!(f, "`{r}` changed or is missing since install"),
        }
    }
}

/// Qué es cada archivo del paquete (por dónde va y su extensión).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tipo {
    Manifiesto,
    Icono,
    Texto,
    Tema,
    ImagenDeTema,
    Fondo,
    Idioma,
    Codigo,
}

impl Tipo {
    /// El tamaño máximo de un archivo de este tipo.
    fn maximo(self) -> u64 {
        match self {
            Tipo::Manifiesto | Tipo::Tema | Tipo::Idioma => MAX_TOML,
            Tipo::Texto => MAX_TEXTO,
            Tipo::Icono => MAX_ICONO,
            Tipo::ImagenDeTema | Tipo::Fondo => comunidad::MAX_FONDO,
            Tipo::Codigo => codigo::MAX_CODIGO,
        }
    }

    fn es_texto(self) -> bool {
        matches!(self, Tipo::Manifiesto | Tipo::Tema | Tipo::Idioma | Tipo::Texto)
    }
}

/// Un archivo del paquete, ya leído y comprobado.
#[derive(Debug, Clone)]
pub struct Archivo {
    /// Ruta relativa con `/` (comprobada: solo partes seguras y en su sitio).
    pub ruta: String,
    pub bytes: Vec<u8>,
}

/// Un tema que trae el paquete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemaDelPaquete {
    /// `temas/<archivo>.toml`.
    pub archivo: String,
    /// Id dentro de la extensión.
    pub id: String,
    pub nombre: String,
}

/// Un paquete comprobado, listo para el diálogo de capacidades y para instalar.
#[derive(Debug, Clone)]
pub struct Paquete {
    pub manifiesto: Manifiesto,
    pub archivos: Vec<Archivo>,
    pub temas: Vec<TemaDelPaquete>,
    pub textos: Textos,
    pub icono: bool,
    /// Lo que importa su código, si trae (ya comprobado contra sus capacidades).
    pub codigo: Option<InfoCodigo>,
}

impl Paquete {
    /// Los códigos de idioma que trae.
    pub fn idiomas(&self) -> Vec<&str> {
        self.textos.idiomas.keys().map(String::as_str).collect()
    }
}

/// ¿Una parte de ruta segura en Windows, Linux y macOS? Solo ASCII de `A-Za-z0-9._-`, sin
/// empezar por `.` ni `-`, sin terminar en `.` y sin nombres reservados de Windows (`CON`,
/// `NUL`, `COM1`…). Así no hay `..`, ni unidades (`C:`), ni flujos alternativos (`a:b`).
pub(crate) fn componente_seguro(c: &str) -> bool {
    !c.is_empty()
        && c.len() <= MAX_COMPONENTE
        && c
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        && !c.starts_with(['.', '-'])
        && !c.ends_with('.')
        && !reservado_windows(c)
}

/// `CON`, `PRN`, `AUX`, `NUL`, `COM0`–`COM9` y `LPT0`–`LPT9`, con o sin extensión.
pub(crate) fn reservado_windows(c: &str) -> bool {
    let base = c.split('.').next().unwrap_or("").to_ascii_uppercase();
    matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (base.len() == 4
            && (base.starts_with("COM") || base.starts_with("LPT"))
            && base.as_bytes()[3].is_ascii_digit())
}

/// Lo que agregan macOS y Windows al comprimir y no se instala.
fn ignorado(ruta: &str) -> bool {
    let mut partes = ruta.split('/').filter(|p| !p.is_empty());
    let ultima = ruta.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    partes.any(|p| p == "__MACOSX")
        || [".DS_Store", "Thumbs.db", "desktop.ini"]
            .iter()
            .any(|n| n.eq_ignore_ascii_case(ultima))
}

/// La extensión de un nombre de archivo, en minúsculas (vacía si no tiene).
fn extension_de(nombre: &str) -> String {
    nombre
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default()
}

/// Qué es el archivo `ruta` (ya partida en carpeta y nombre), o por qué no puede ir.
fn clasificar(ruta: &str, carpeta: Option<&str>, nombre: &str) -> Result<Tipo, Problema> {
    let ext = extension_de(nombre);
    let tipo = match (carpeta, ext.as_str()) {
        (None, "wasm") if nombre == codigo::ARCHIVO => Some(Tipo::Codigo),
        (None, "toml") if nombre == marca::MANIFIESTO => Some(Tipo::Manifiesto),
        (None, "png") if nombre == "icono.png" => Some(Tipo::Icono),
        (None, "txt" | "md") => Some(Tipo::Texto),
        (None, "") if TEXTOS_SIN_EXTENSION.iter().any(|t| t.eq_ignore_ascii_case(nombre)) => {
            Some(Tipo::Texto)
        }
        (Some("temas"), "toml") => Some(Tipo::Tema),
        (Some("temas"), "png" | "jpg" | "jpeg") => Some(Tipo::ImagenDeTema),
        (Some("fondos"), "png" | "jpg" | "jpeg") => Some(Tipo::Fondo),
        (Some("locales"), "toml") => Some(Tipo::Idioma),
        _ => None,
    };
    match tipo {
        Some(t) => Ok(t),
        None if PERMITIDAS.contains(&ext.as_str()) => Err(Problema::RutaInesperada(ruta.to_owned())),
        None => Err(Problema::TipoNoPermitido(ruta.to_owned())),
    }
}

/// Las partes de `ruta` si todas son seguras (sin la `/` final de una carpeta).
fn partes_seguras(ruta: &str) -> Result<Vec<&str>, Problema> {
    let sin_barra = ruta.strip_suffix('/').unwrap_or(ruta);
    let partes: Vec<&str> = sin_barra.split('/').collect();
    if partes.iter().all(|p| componente_seguro(p)) {
        Ok(partes)
    } else {
        Err(Problema::RutaInsegura(ruta.to_owned()))
    }
}

/// Lee `ruta` y comprueba el paquete.
pub fn analizar(ruta: &Path) -> Result<Paquete, Problema> {
    let largo = std::fs::metadata(ruta).map_err(Problema::Leer)?.len();
    if largo > MAX_PAQUETE {
        return Err(Problema::PaqueteGrande);
    }
    let bytes = std::fs::read(ruta).map_err(Problema::Leer)?;
    analizar_bytes(&bytes)
}

/// Comprueba un paquete que ya está en memoria.
pub fn analizar_bytes(bytes: &[u8]) -> Result<Paquete, Problema> {
    if bytes.len() as u64 > MAX_PAQUETE {
        return Err(Problema::PaqueteGrande);
    }
    let zip = Zip::abrir(bytes, MAX_ARCHIVOS).map_err(|e| match e {
        ErrorZip::DemasiadasEntradas => Problema::DemasiadosArchivos,
        e => Problema::Zip(e),
    })?;
    let entradas: Vec<_> = zip.entradas().iter().filter(|e| !ignorado(&e.nombre)).collect();

    // Todo dentro de una sola carpeta con el manifiesto: se quita esa carpeta.
    let prefijo = if entradas.iter().any(|e| e.nombre == marca::MANIFIESTO) {
        String::new()
    } else {
        entradas
            .first()
            .and_then(|e| e.nombre.split_once('/'))
            .map(|(p, _)| format!("{p}/"))
            .filter(|p| {
                entradas.iter().all(|e| e.nombre.starts_with(p.as_str()))
                    && entradas.iter().any(|e| e.nombre == format!("{p}{}", marca::MANIFIESTO))
            })
            .unwrap_or_default()
    };

    // Primera pasada: rutas, tipos y tamaños declarados (sin inflar nada).
    let mut elegidas = Vec::new();
    let mut vistas = BTreeSet::new();
    let mut total = 0u64;
    for e in &entradas {
        let ruta = &e.nombre[prefijo.len()..];
        if ruta.is_empty() {
            // La carpeta quitada.
            continue;
        }
        let partes = partes_seguras(ruta)?;
        if e.directorio {
            if partes.len() > 1 {
                return Err(Problema::RutaInesperada(ruta.to_owned()));
            }
            continue;
        }
        let (carpeta, nombre) = match partes.as_slice() {
            [nombre] => (None, *nombre),
            [carpeta, nombre] => (Some(*carpeta), *nombre),
            _ => return Err(Problema::RutaInesperada(ruta.to_owned())),
        };
        let tipo = clasificar(ruta, carpeta, nombre)?;
        if !vistas.insert(ruta.to_ascii_lowercase()) {
            return Err(Problema::RutaRepetida(ruta.to_owned()));
        }
        if e.tamano > tipo.maximo() {
            return Err(Problema::ArchivoGrande(ruta.to_owned()));
        }
        total += e.tamano;
        if total > MAX_TOTAL {
            return Err(Problema::DemasiadoGrande);
        }
        elegidas.push((*e, ruta.to_owned(), tipo));
    }

    // Segunda pasada: inflar (nunca más de lo declarado) y mirar el contenido.
    let mut archivos: BTreeMap<String, (Tipo, Vec<u8>)> = BTreeMap::new();
    for (e, ruta, tipo) in elegidas {
        let bytes = zip.leer(e, tipo.maximo()).map_err(Problema::Zip)?;
        if tipo.es_texto() && (std::str::from_utf8(&bytes).is_err() || bytes.contains(&0)) {
            return Err(Problema::ContenidoInvalido(ruta));
        }
        if tipo == Tipo::Icono && !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err(Problema::ContenidoInvalido(ruta));
        }
        archivos.insert(ruta, (tipo, bytes));
    }
    let texto_de = |ruta: &str| -> &str {
        archivos
            .get(ruta)
            .and_then(|(_, b)| std::str::from_utf8(b).ok())
            .unwrap_or_default()
    };

    let manifiesto = match archivos.get(marca::MANIFIESTO) {
        Some(_) => manifiesto::leer(texto_de(marca::MANIFIESTO)).map_err(Problema::Manifiesto)?,
        None => return Err(Problema::SinManifiesto),
    };
    if let Some(i) = manifiesto.incompatible() {
        return Err(Problema::Incompatible(i));
    }

    // Temas: el formato de siempre, y su imagen tiene que venir en `temas/`.
    let mut temas: Vec<TemaDelPaquete> = Vec::new();
    for (ruta, _) in archivos.iter().filter(|(_, (t, _))| *t == Tipo::Tema) {
        if temas.len() >= MAX_TEMAS {
            return Err(Problema::DemasiadosTemas);
        }
        let leido = comunidad::leer(texto_de(ruta)).map_err(|problema| Problema::Tema {
            archivo: ruta.clone(),
            problema,
        })?;
        if temas.iter().any(|t| t.id == leido.id) {
            return Err(Problema::TemaRepetido(leido.id));
        }
        if let Some(fondo) = &leido.fondo {
            let error = |problema| Problema::FondoDeTema { archivo: ruta.clone(), problema };
            if !componente_seguro(fondo) {
                return Err(error(comunidad::Fondo::Ruta));
            }
            let (_, imagen) = archivos
                .get(&format!("temas/{fondo}"))
                .ok_or_else(|| error(comunidad::Fondo::NoExiste))?;
            comunidad::comprobar_bytes(fondo, imagen).map_err(error)?;
        }
        temas.push(TemaDelPaquete {
            archivo: ruta.clone(),
            id: leido.id,
            nombre: leido.nombre,
        });
    }
    // Las imágenes de los temas, también las que ningún tema usa.
    for (ruta, (_, bytes)) in archivos.iter().filter(|(_, (t, _))| *t == Tipo::ImagenDeTema) {
        comunidad::comprobar_bytes(ruta, bytes).map_err(|_| Problema::ContenidoInvalido(ruta.clone()))?;
    }

    // Fondos sueltos: los de `[[fondos]]` tienen que estar; los demás, ser imágenes.
    for f in &manifiesto.fondos {
        let (_, bytes) = archivos.get(&f.archivo).ok_or_else(|| Problema::Fondo {
            id: f.id.clone(),
            problema: comunidad::Fondo::NoExiste,
        })?;
        comunidad::comprobar_bytes(&f.archivo, bytes).map_err(|problema| Problema::Fondo {
            id: f.id.clone(),
            problema,
        })?;
    }
    for (ruta, (_, bytes)) in archivos.iter().filter(|(_, (t, _))| *t == Tipo::Fondo) {
        comunidad::comprobar_bytes(ruta, bytes).map_err(|_| Problema::ContenidoInvalido(ruta.clone()))?;
    }

    // Traducciones de la propia extensión.
    let mut textos = Textos::default();
    for (ruta, _) in archivos.iter().filter(|(_, (t, _))| *t == Tipo::Idioma) {
        if textos.idiomas.len() >= textos::MAX_IDIOMAS {
            return Err(Problema::DemasiadosIdiomas);
        }
        let error = |problema| Problema::Idioma { archivo: ruta.clone(), problema };
        let codigo = ruta
            .strip_prefix("locales/")
            .and_then(|n| n.strip_suffix(".toml"))
            .unwrap_or_default();
        if !textos::codigo_valido(codigo) {
            return Err(error(ErrorTextos::Codigo(codigo.to_owned())));
        }
        let idioma = textos::leer(texto_de(ruta)).map_err(error)?;
        textos.idiomas.insert(codigo.to_owned(), idioma);
    }

    if !temas.is_empty() && !manifiesto.pide(Capacidad::Temas) {
        return Err(Problema::SinDeclarar(Capacidad::Temas));
    }
    if !manifiesto.fondos.is_empty() && !manifiesto.pide(Capacidad::Fondos) {
        return Err(Problema::SinDeclarar(Capacidad::Fondos));
    }

    // El código: tiene que venir si (y solo si) el manifiesto dice `mundo`, y ser un componente
    // de este mundo que solo use lo que pide.
    let info_codigo = match (archivos.get(codigo::ARCHIVO), manifiesto.con_codigo()) {
        (None, false) => None,
        (None, true) => return Err(Problema::FaltaCodigo),
        (Some(_), false) => return Err(Problema::CodigoSinMundo),
        (Some((_, bytes)), true) => {
            let info = codigo::revisar(bytes).map_err(Problema::Codigo)?;
            // La versión del mundo del código tiene que ser la del manifiesto (si no es una que la
            // app da, el paquete ya quedó incompatible).
            if let Some(v) = manifiesto.version_mundo() {
                codigo::para_mundo(&info, v).map_err(Problema::Codigo)?;
            }
            codigo::con_capacidades(&info, &manifiesto.capacidades).map_err(Problema::Codigo)?;
            Some(info)
        }
    };

    let icono = archivos.contains_key("icono.png");
    Ok(Paquete {
        manifiesto,
        archivos: archivos
            .into_iter()
            .map(|(ruta, (_, bytes))| Archivo { ruta, bytes })
            .collect(),
        temas,
        textos,
        icono,
        codigo: info_codigo,
    })
}

/// Comprime la carpeta `carpeta` (la de una extensión, con su `extension.toml`) como paquete.
/// Sirve para el ejemplo y las pruebas; no comprueba nada (eso lo hace [`analizar_bytes`]).
/// No sigue enlaces.
pub fn empaquetar(carpeta: &Path) -> io::Result<Vec<u8>> {
    fn agregar(
        z: &mut crate::zip::escribir::Escritor,
        base: &Path,
        dir: &Path,
        hondo: usize,
    ) -> io::Result<()> {
        let mut entradas: Vec<_> = std::fs::read_dir(dir)?.collect::<Result<_, _>>()?;
        entradas.sort_by_key(|e| e.file_name());
        for e in entradas {
            let tipo = e.file_type()?;
            let ruta = e.path();
            let relativa = ruta
                .strip_prefix(base)
                .map_err(io::Error::other)?
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            if tipo.is_dir() && hondo < 2 {
                agregar(z, base, &ruta, hondo + 1)?;
            } else if tipo.is_file() {
                z.agregar(&relativa, &std::fs::read(&ruta)?);
            }
        }
        Ok(())
    }
    let mut z = crate::zip::escribir::Escritor::new();
    agregar(&mut z, carpeta, carpeta, 0)?;
    Ok(z.terminar())
}

#[cfg(test)]
pub(crate) mod pruebas {
    //! Lo que usan las pruebas de este crate para armar paquetes.
    use crate::zip::escribir::Escritor;

    pub const MANIFIESTO: &str = r#"
formato = 1
id = "prueba"
nombre = "Prueba"
version = "1.0.0"
autor = "Alguien"
licencia = "CC0-1.0"
capacidades = ["temas", "fondos"]

[[fondos]]
id = "cielo"
nombre = "Cielo"
archivo = "fondos/cielo.png"
"#;

    pub const TEMA: &str = r##"
formato = 1
id = "noche"
nombre = "Noche"
fondo = "noche.png"

[colores]
bg = "#0D0A1F"
sidebar = "#08061A"
surface = "#161130"
surface2 = "#211947"
accent = "#FF4F9A"
accent_text = "#0D0A1F"
accent_soft = "#FF8CC0"
text_primary = "#F3EEFF"
text_secondary = "#B6A9D6"
"##;

    /// La cabecera de un PNG de `ancho × alto` (es lo que se comprueba).
    pub fn png(ancho: u32, alto: u32) -> Vec<u8> {
        let mut v = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        v.extend(ancho.to_be_bytes());
        v.extend(alto.to_be_bytes());
        v.extend([8, 6, 0, 0, 0]);
        v
    }

    /// Los archivos de un paquete bueno, para cambiar o agregar alguno.
    pub fn archivos() -> Vec<(String, Vec<u8>)> {
        vec![
            ("extension.toml".into(), MANIFIESTO.as_bytes().to_vec()),
            ("temas/noche.toml".into(), TEMA.as_bytes().to_vec()),
            ("temas/noche.png".into(), png(1920, 1080)),
            ("fondos/cielo.png".into(), png(1280, 720)),
            ("locales/en.toml".into(), b"nombre = \"Test\"\n[temas]\nnoche = \"Night\"\n".to_vec()),
            ("LICENSE".into(), b"CC0".to_vec()),
        ]
    }

    /// Un manifiesto con código que pide `capacidades` (ya escritas como TOML).
    pub fn manifiesto_con_codigo(version: &str, capacidades: &str) -> String {
        format!(
            "formato = 1\nid = \"codigo\"\nnombre = \"Con código\"\nversion = \"{version}\"\n\
             autor = \"Alguien\"\nlicencia = \"MIT\"\nmundo = \"{}@0.1.0\"\n\
             capacidades = [{capacidades}]\n",
            crate::marca::PAQUETE_WIT
        )
    }

    /// Un paquete con código: el manifiesto y el componente.
    pub fn con_codigo(version: &str, capacidades: &str, wasm: &[u8]) -> Vec<u8> {
        zip_de(&[
            ("extension.toml".into(), manifiesto_con_codigo(version, capacidades).into_bytes()),
            ("extension.wasm".into(), wasm.to_vec()),
        ])
    }

    pub fn zip_de(archivos: &[(String, Vec<u8>)]) -> Vec<u8> {
        let mut z = Escritor::new();
        for (ruta, bytes) in archivos {
            z.agregar(ruta, bytes);
        }
        z.terminar()
    }

    /// El paquete bueno con `ruta` agregada (o cambiada).
    pub fn con(ruta: &str, bytes: &[u8]) -> Vec<u8> {
        let mut a = archivos();
        a.retain(|(r, _)| r != ruta);
        a.push((ruta.to_owned(), bytes.to_vec()));
        zip_de(&a)
    }
}

#[cfg(test)]
mod tests {
    use super::pruebas::*;
    use super::*;
    use crate::zip::escribir::{Escritor, Opciones};

    fn error(bytes: &[u8]) -> Problema {
        analizar_bytes(bytes).expect_err("debía rechazarse")
    }

    #[test]
    fn un_paquete_bueno() {
        let p = analizar_bytes(&zip_de(&archivos())).unwrap();
        assert_eq!(p.manifiesto.id, "prueba");
        assert_eq!(p.temas.len(), 1);
        assert_eq!(p.temas[0].id, "noche");
        assert_eq!(p.idiomas(), ["en"]);
        assert!(!p.icono);
        let rutas: Vec<_> = p.archivos.iter().map(|a| a.ruta.as_str()).collect();
        assert_eq!(
            rutas,
            ["LICENSE", "extension.toml", "fondos/cielo.png", "locales/en.toml", "temas/noche.png", "temas/noche.toml"]
        );
    }

    #[test]
    fn todo_dentro_de_una_carpeta_y_lo_de_macos() {
        let mut a: Vec<(String, Vec<u8>)> = archivos()
            .into_iter()
            .map(|(r, b)| (format!("mi-ext/{r}"), b))
            .collect();
        a.push(("__MACOSX/mi-ext/._extension.toml".into(), b"basura".to_vec()));
        a.push(("mi-ext/temas/.DS_Store".into(), b"basura".to_vec()));
        a.push(("mi-ext/Thumbs.db".into(), b"basura".to_vec()));
        let p = analizar_bytes(&zip_de(&a)).unwrap();
        assert!(p.archivos.iter().all(|f| !f.ruta.starts_with("mi-ext")));
        assert_eq!(p.archivos.len(), 6);
    }

    /// Zip-slip y rutas absolutas: nada que pueda salirse de la carpeta (ni con `\`, ni con una
    /// unidad, ni con un flujo alternativo de NTFS) pasa la comprobación.
    #[test]
    fn rechaza_rutas_que_salen_de_la_carpeta() {
        for mala in [
            "../settings.ini",
            "../../settings.ini",
            "temas/../../settings.ini",
            "..\\..\\settings.ini",
            "temas\\..\\..\\x.toml",
            "/etc/passwd",
            "/temas/a.toml",
            "\\temas\\a.toml",
            "C:/Windows/x.toml",
            "C:x.toml",
            "C:\\x.toml",
            "//servidor/recurso/a.toml",
            "temas/./a.toml",
            "temas//a.toml",
            "temas/a.toml:Zone.Identifier",
            "temas/CON.toml",
            "temas/nul.png",
            "fondos/COM1.png",
            "temas/a.toml.",
            "temas/á.toml",
            "temas/a b.toml",
            "temas/a\0.toml",
            ".oculto.txt",
            "-x.txt",
        ] {
            match error(&con(mala, b"x")) {
                Problema::RutaInsegura(_) => {}
                otro => panic!("{mala:?}: {otro}"),
            }
        }
    }

    #[test]
    fn rechaza_ejecutables_librerias_y_scripts() {
        for malo in [
            "axolot.exe", "temas/a.dll", "x.so", "x.dylib", "a.bat", "a.cmd", "a.ps1", "a.sh",
            "a.js", "a.py", "a.lua", "a.vbs", "a.msi", "a.scr", "a.lnk", "a.jar", "a.html",
            "fondos/a.svg", "temas/a.zip", "x",
        ] {
            match error(&con(malo, b"MZ\x90\0")) {
                Problema::TipoNoPermitido(r) => assert_eq!(r, malo),
                otro => panic!("{malo}: {otro}"),
            }
        }
        // Código ya compilado (`.cwasm`), nunca; `.wasm` solo en la raíz y con ese nombre.
        for malo in ["extension.cwasm", "a.cwasm", "temas/a.cwasm"] {
            assert!(matches!(error(&con(malo, b"\x7fELF")), Problema::TipoNoPermitido(_)), "{malo}");
        }
        for fuera in ["otro.wasm", "temas/extension.wasm"] {
            assert!(matches!(error(&con(fuera, b"\0asm")), Problema::RutaInesperada(_)), "{fuera}");
        }
        // Sin `mundo` en el manifiesto, el código sobra.
        assert!(matches!(
            error(&con("extension.wasm", &crate::codigo::pruebas::vacio())),
            Problema::CodigoSinMundo
        ));
        // Un tipo bueno en un sitio que no es el suyo.
        for fuera in ["otra/a.png", "temas/sub/a.toml", "fondos/a.toml", "a.png", "locales/en.md"] {
            assert!(matches!(error(&con(fuera, b"x")), Problema::RutaInesperada(_)), "{fuera}");
        }
    }

    #[test]
    fn el_contenido_tiene_que_ser_lo_que_dice() {
        // Un .exe con nombre de imagen.
        assert!(matches!(
            error(&con("fondos/cielo.png", b"MZ\x90\0\x03")),
            Problema::Fondo { problema: comunidad::Fondo::Tipo, .. }
        ));
        assert!(matches!(
            error(&con("fondos/otro.png", b"MZ\x90\0\x03")),
            Problema::ContenidoInvalido(_)
        ));
        assert!(matches!(error(&con("icono.png", b"GIF89a")), Problema::ContenidoInvalido(_)));
        // Texto que no es UTF-8 o con NUL.
        assert!(matches!(error(&con("README.md", b"\xff\xfe")), Problema::ContenidoInvalido(_)));
        assert!(matches!(error(&con("LICENSE", b"a\0b")), Problema::ContenidoInvalido(_)));
    }

    /// Bombas ZIP: los límites se miran con los tamaños declarados antes de inflar, y al inflar
    /// nunca sale más de lo declarado.
    #[test]
    fn limites_de_tamano_y_cantidad() {
        assert!(matches!(
            analizar_bytes(&vec![0u8; MAX_PAQUETE as usize + 1]),
            Err(Problema::PaqueteGrande)
        ));
        // Demasiadas entradas.
        let mut a = archivos();
        for i in 0..MAX_ARCHIVOS {
            a.push((format!("nota{i}.txt"), b"x".to_vec()));
        }
        assert!(matches!(error(&zip_de(&a)), Problema::DemasiadosArchivos));
        // Una imagen de más de 8 MiB (ceros: comprimida ocupa poco): ni se infla.
        let grande = vec![0u8; comunidad::MAX_FONDO as usize + 1];
        assert!(matches!(error(&con("fondos/cielo.png", &grande)), Problema::ArchivoGrande(_)));
        // Un texto de más de 256 KiB.
        assert!(matches!(
            error(&con("README.md", &vec![b'a'; MAX_TEXTO as usize + 1])),
            Problema::ArchivoGrande(_)
        ));
        // Muchas entradas que, juntas, dicen pasar de 64 MiB (cada una dentro de su límite).
        let mut z = Escritor::new();
        for (r, b) in archivos() {
            z.agregar(&r, &b);
        }
        for i in 0..9 {
            z.agregar_con(
                format!("fondos/f{i}.png").as_bytes(),
                &png(10, 10),
                &Opciones { tamano_declarado: Some(8 * 1024 * 1024), ..Default::default() },
            );
        }
        assert!(matches!(error(&z.terminar()), Problema::DemasiadoGrande));
        // Dice 24 bytes pero inflado da 4 MiB: se corta y se rechaza.
        let mut z = Escritor::new();
        for (r, b) in archivos() {
            z.agregar(&r, &b);
        }
        z.agregar_con(
            b"fondos/bomba.png",
            &vec![0u8; 4 << 20],
            &Opciones { tamano_declarado: Some(24), ..Default::default() },
        );
        assert!(matches!(error(&z.terminar()), Problema::Zip(ErrorZip::Danado(_))));
    }

    #[test]
    fn rutas_repetidas() {
        let mut a = archivos();
        a.push(("TEMAS/Noche.TOML".into(), TEMA.as_bytes().to_vec()));
        // `TEMAS/…` no es `temas/…`: queda fuera de sitio antes de llegar a repetirse.
        assert!(matches!(error(&zip_de(&a)), Problema::RutaInesperada(_)));
        let mut a = archivos();
        a.push(("temas/NOCHE.toml".into(), TEMA.as_bytes().to_vec()));
        assert!(matches!(error(&zip_de(&a)), Problema::RutaRepetida(_)));
    }

    #[test]
    fn manifiesto_y_contenido() {
        let sin: Vec<_> = archivos().into_iter().filter(|(r, _)| r != "extension.toml").collect();
        assert!(matches!(error(&zip_de(&sin)), Problema::SinManifiesto));
        let m = MANIFIESTO.replace("autor = \"Alguien\"\n", "");
        assert!(matches!(
            error(&con("extension.toml", m.as_bytes())),
            Problema::Manifiesto(ErrorManifiesto::Falta("autor"))
        ));
        let m = format!("app = \">=99\"\n{MANIFIESTO}");
        assert!(matches!(
            error(&con("extension.toml", m.as_bytes())),
            Problema::Incompatible(Incompatible::VersionApp(_))
        ));
        // Temas sin pedir `temas`, y fondos sin pedir `fondos`.
        let m = MANIFIESTO.replace("[\"temas\", \"fondos\"]", "[\"fondos\"]");
        assert!(matches!(
            error(&con("extension.toml", m.as_bytes())),
            Problema::SinDeclarar(Capacidad::Temas)
        ));
        let m = MANIFIESTO.replace("[\"temas\", \"fondos\"]", "[\"temas\"]");
        assert!(matches!(
            error(&con("extension.toml", m.as_bytes())),
            Problema::SinDeclarar(Capacidad::Fondos)
        ));
        // Un tema mal escrito, uno repetido y uno cuya imagen falta.
        assert!(matches!(
            error(&con("temas/noche.toml", b"formato = 1\nid = ")),
            Problema::Tema { .. }
        ));
        assert!(matches!(
            error(&con("temas/otra.toml", TEMA.as_bytes())),
            Problema::TemaRepetido(id) if id == "noche"
        ));
        let mut a = archivos();
        a.retain(|(r, _)| r != "temas/noche.png");
        assert!(matches!(
            error(&zip_de(&a)),
            Problema::FondoDeTema { problema: comunidad::Fondo::NoExiste, .. }
        ));
        // Un fondo declarado que no viene.
        let mut a = archivos();
        a.retain(|(r, _)| r != "fondos/cielo.png");
        assert!(matches!(
            error(&zip_de(&a)),
            Problema::Fondo { problema: comunidad::Fondo::NoExiste, .. }
        ));
        // Un idioma con un nombre que no es un código.
        assert!(matches!(
            error(&con("locales/espanol.toml", b"nombre = \"x\"")),
            Problema::Idioma { problema: ErrorTextos::Codigo(_), .. }
        ));
    }

    #[test]
    fn partes_seguras_y_reservadas() {
        assert!(componente_seguro("lago_amanecer-2.png"));
        assert!(componente_seguro("LICENSE"));
        for mala in ["", ".", "..", ".x", "-x", "x.", "con", "Con.png", "LPT9.txt", "a:b", "a b", "ñ"] {
            assert!(!componente_seguro(mala), "{mala}");
        }
        assert!(componente_seguro("console.png"));
        assert!(componente_seguro("COM.png"));
    }

    #[test]
    fn paquetes_con_codigo() {
        use crate::codigo::pruebas::{que_importa, vacio};
        use crate::codigo::{ErrorCodigo, Interfaz};
        let p = analizar_bytes(&con_codigo("1.0.0", "\"eventos.sesion\"", &vacio())).unwrap();
        assert_eq!(p.manifiesto.capacidades, [Capacidad::EventosSesion]);
        assert_eq!(p.codigo.as_ref().map(|c| c.importa.len()), Some(1));
        // Importa avisos: hace falta `notificar`.
        let avisos = que_importa(&format!("{}/avisos@0.1.0", crate::marca::PAQUETE_WIT));
        assert!(matches!(
            error(&con_codigo("1.0.0", "\"eventos.sesion\"", &avisos)),
            Problema::Codigo(ErrorCodigo::SinCapacidad { capacidad: Capacidad::Notificar, .. })
        ));
        let p = analizar_bytes(&con_codigo("1.0.0", "\"notificar\"", &avisos)).unwrap();
        assert_eq!(p.codigo.unwrap().importa, [Interfaz::Tipos, Interfaz::Avisos]);
        // WASI u otra cosa que la app no da.
        assert!(matches!(
            error(&con_codigo("1.0.0", "", &que_importa("wasi:filesystem/types@0.2.0"))),
            Problema::Codigo(ErrorCodigo::ImportaDesconocido(_))
        ));
        // Un módulo suelto o lo que deja wasmtime al compilar con el nombre del código.
        let modulo = wat::parse_str("(module)").unwrap();
        assert!(matches!(
            error(&con_codigo("1.0.0", "", &modulo)),
            Problema::Codigo(ErrorCodigo::NoEsComponente)
        ));
        assert!(matches!(
            error(&con_codigo("1.0.0", "", b"\x7fELF\x02\x01\x01\0")),
            Problema::Codigo(ErrorCodigo::NoEsComponente)
        ));
        // `mundo` sin código.
        let solo = zip_de(&[(
            "extension.toml".into(),
            manifiesto_con_codigo("1.0.0", "").into_bytes(),
        )]);
        assert!(matches!(error(&solo), Problema::FaltaCodigo));
        // Más grande que el límite del código.
        let mut grande = vacio();
        grande.resize(crate::codigo::MAX_CODIGO as usize + 1, 0);
        assert!(matches!(
            error(&con_codigo("1.0.0", "", &grande)),
            Problema::ArchivoGrande(r) if r == "extension.wasm"
        ));
        // El código de la 0.1 con un manifiesto que dice 0.2 (y al revés): no.
        let cambiado = |mundo: &str, wasm: Vec<u8>| {
            zip_de(&[
                (
                    "extension.toml".into(),
                    manifiesto_con_codigo("1.0.0", "").replace("@0.1.0", mundo).into_bytes(),
                ),
                ("extension.wasm".into(), wasm),
            ])
        };
        assert!(matches!(
            error(&cambiado("@0.2.0", vacio())),
            Problema::Codigo(ErrorCodigo::MundoDistinto(v)) if v == "0.1.0"
        ));
        assert!(matches!(
            error(&cambiado("@0.1.0", crate::codigo::pruebas::vacio_02())),
            Problema::Codigo(ErrorCodigo::MundoDistinto(v)) if v == "0.2.0"
        ));
        assert!(analizar_bytes(&cambiado("@0.2.0", crate::codigo::pruebas::vacio_02())).is_ok());
        // Para otra versión del mundo: incompatible.
        let otro = zip_de(&[
            (
                "extension.toml".into(),
                manifiesto_con_codigo("1.0.0", "")
                    .replace("@0.1.0", "@0.3.0")
                    .into_bytes(),
            ),
            ("extension.wasm".into(), vacio()),
        ]);
        assert!(matches!(error(&otro), Problema::Incompatible(Incompatible::Mundo(_))));
    }
}
