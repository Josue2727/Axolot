//! Settings presets: the built-in picture presets, and the user's own presets, which are saved as
//! `<settings folder>/presets/*.toml` and can be exported and imported to share them.
//!
//! A preset file only carries the keys in [`CLAVES`] (stream and picture settings), each checked
//! against its type and range. Anything else in an imported file is ignored, so a shared file can
//! never touch accounts, tokens, file paths or the local HTTP control.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use crate::settings::{Codec, FpsPreset, ResolutionPreset, Settings};

// ---------------------------------------------------------------------------
// Picture presets
// ---------------------------------------------------------------------------

/// Built-in picture presets (Remote Play and the capture card viewer).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Imagen {
    Natural,
    Vivo,
    Cine,
    PixelPerfecto,
    /// The CRT TV filter of the capture card viewer, no sharpening and a little more color.
    RetroCrt,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct ValoresImagen {
    brillo: f64,
    contraste: f64,
    gamma: f64,
    saturacion: f64,
    temperatura: f64,
    /// 0 = sharpening off (`plus/upscaler = off`).
    nitidez: f64,
    viveza: f64,
    fxaa: bool,
    entero: bool,
    /// The capture card viewer's retro filter (a [`FILTROS_RETRO`] key).
    retro: &'static str,
}

impl Imagen {
    pub const TODOS: [Imagen; 5] = [
        Imagen::Natural,
        Imagen::Vivo,
        Imagen::Cine,
        Imagen::PixelPerfecto,
        Imagen::RetroCrt,
    ];

    /// Stable id (the Settings select and the local HTTP control).
    pub fn id(self) -> &'static str {
        match self {
            Imagen::Natural => "natural",
            Imagen::Vivo => "vivid",
            Imagen::Cine => "cinema",
            Imagen::PixelPerfecto => "pixel",
            Imagen::RetroCrt => "retro_crt",
        }
    }

    pub fn de_id(id: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|p| p.id() == id)
    }

    fn valores(self) -> ValoresImagen {
        match self {
            // The defaults: what the stream sends, with the usual light sharpening and vibrance.
            Imagen::Natural => ValoresImagen {
                brillo: 0.0,
                contraste: 1.0,
                gamma: 1.0,
                saturacion: 1.0,
                temperatura: 0.0,
                nitidez: 0.2,
                viveza: 0.15,
                fxaa: false,
                entero: false,
                retro: "off",
            },
            Imagen::Vivo => ValoresImagen {
                brillo: 0.0,
                contraste: 1.1,
                gamma: 1.0,
                saturacion: 1.2,
                temperatura: 0.0,
                nitidez: 0.35,
                viveza: 0.35,
                fxaa: false,
                entero: false,
                retro: "off",
            },
            // A bit more contrast, deeper midtones (gamma below 1 darkens them) and warmer.
            Imagen::Cine => ValoresImagen {
                brillo: 0.0,
                contraste: 1.1,
                gamma: 0.95,
                saturacion: 0.95,
                temperatura: 0.15,
                nitidez: 0.1,
                viveza: 0.1,
                fxaa: false,
                entero: false,
                retro: "off",
            },
            // Untouched pixels: no sharpening, vibrance or smoothing, and integer scaling in the
            // capture card viewer.
            Imagen::PixelPerfecto => ValoresImagen {
                brillo: 0.0,
                contraste: 1.0,
                gamma: 1.0,
                saturacion: 1.0,
                temperatura: 0.0,
                nitidez: 0.0,
                viveza: 0.0,
                fxaa: false,
                entero: true,
                retro: "off",
            },
            // The scanlines and the mask do the work: no sharpening (it would sharpen the
            // scanlines too) and a little more color, as on an old TV.
            Imagen::RetroCrt => ValoresImagen {
                brillo: 0.0,
                contraste: 1.0,
                gamma: 1.0,
                saturacion: 1.1,
                temperatura: 0.0,
                nitidez: 0.0,
                viveza: 0.0,
                fxaa: false,
                entero: false,
                retro: "crt",
            },
        }
    }
}

/// Sharpening as the renderer sees it: `plus/upscaler = off` turns it off.
fn nitidez_efectiva(s: &Settings) -> f64 {
    match s.plus_upscaler().trim().to_ascii_lowercase().as_str() {
        "off" | "no" | "apagado" | "ninguno" => 0.0,
        _ => s.plus_nitidez(),
    }
}

fn poner_nitidez(s: &mut Settings, v: f64) {
    if v > 0.0 {
        s.set_plus_upscaler("fsr".to_owned());
        s.set_plus_nitidez(v);
    } else {
        s.set_plus_upscaler("off".to_owned());
    }
}

/// Writes a picture preset. It also drops the color LUT (a preset is a whole look).
pub fn aplicar_imagen(s: &mut Settings, p: Imagen) {
    let v = p.valores();
    s.set_plus_brillo(v.brillo);
    s.set_plus_contraste(v.contraste);
    s.set_plus_gamma(v.gamma);
    s.set_plus_saturacion(v.saturacion);
    s.set_plus_temperatura(v.temperatura);
    poner_nitidez(s, v.nitidez);
    s.set_plus_viveza(v.viveza);
    s.set_plus_fxaa(v.fxaa);
    s.set_plus_visor_entero(v.entero);
    s.set_plus_visor_retro(v.retro.to_owned());
    s.set_plus_lut(String::new());
    s.set_plus_lut_fuerza(1.0);
}

/// The picture preset that matches the settings now (`None` = changed by hand).
pub fn imagen_actual(s: &Settings) -> Option<Imagen> {
    let cerca = |a: f64, b: f64| (a - b).abs() < 0.001;
    Imagen::TODOS.into_iter().find(|p| {
        let v = p.valores();
        cerca(s.plus_brillo(), v.brillo)
            && cerca(s.plus_contraste(), v.contraste)
            && cerca(s.plus_gamma(), v.gamma)
            && cerca(s.plus_saturacion(), v.saturacion)
            && cerca(s.plus_temperatura(), v.temperatura)
            && cerca(nitidez_efectiva(s), v.nitidez)
            && cerca(s.plus_viveza(), v.viveza)
            && s.plus_fxaa() == v.fxaa
            && s.plus_visor_entero() == v.entero
            && opcion(FILTROS_RETRO, &s.plus_visor_retro()) == v.retro
            && s.plus_lut().is_empty()
    })
}

// ---------------------------------------------------------------------------
// The keys a preset file can carry
// ---------------------------------------------------------------------------

/// The capture card viewer's retro filters, game lines and picture shapes, as saved in Settings
/// (the first one is what an empty or unknown value means). `chiaki_captura::retro` reads the
/// same keys.
pub const FILTROS_RETRO: &[&str] = &["off", "crt", "pvm", "scanlines", "sharp", "slang"];
pub const LINEAS_RETRO: &[&str] = &["auto", "224", "240", "480"];
pub const FORMAS: &[&str] = &["auto", "4:3", "8:7", "16:9"];

/// The value from `lista` that `v` means: empty or unknown = the first one.
fn opcion(lista: &'static [&'static str], v: &str) -> &'static str {
    let v = v.trim();
    lista.iter().copied().find(|o| *o == v).unwrap_or(lista[0])
}

/// A value in a preset file.
#[derive(Clone, Debug, PartialEq)]
pub enum Valor {
    Bool(bool),
    Num(f64),
    Texto(String),
}

impl fmt::Display for Valor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Valor::Bool(b) => write!(f, "{b}"),
            Valor::Num(n) => write!(f, "{n}"),
            Valor::Texto(t) => write!(f, "{t}"),
        }
    }
}

/// What a key accepts.
#[derive(Clone, Copy, Debug)]
enum Tipo {
    Resolucion,
    Fps,
    Codec,
    /// kbps, 0 = automatic, up to 100 Mbps (the Settings slider).
    Tasa,
    Rango(f64, f64),
    Bool,
    /// One of a fixed list of words.
    Opcion(&'static [&'static str]),
}

impl Tipo {
    fn acepta(self, v: &Valor) -> bool {
        match (self, v) {
            (Tipo::Resolucion, Valor::Texto(t)) => resolucion_de(t).is_some(),
            (Tipo::Fps, Valor::Num(n)) => fps_de(*n).is_some(),
            (Tipo::Codec, Valor::Texto(t)) => codec_de(t).is_some(),
            (Tipo::Tasa, Valor::Num(n)) => n.fract() == 0.0 && (0.0..=100_000.0).contains(n),
            (Tipo::Rango(a, b), Valor::Num(n)) => n.is_finite() && (a..=b).contains(n),
            (Tipo::Bool, Valor::Bool(_)) => true,
            (Tipo::Opcion(lista), Valor::Texto(t)) => lista.contains(&t.as_str()),
            _ => false,
        }
    }
}

pub struct Clave {
    /// The key in the file (`stream.home.ps5.resolution`).
    pub id: &'static str,
    tipo: Tipo,
    leer: fn(&Settings) -> Valor,
    /// Writes an already checked value.
    escribir: fn(&mut Settings, &Valor),
}

fn resolucion_txt(r: ResolutionPreset) -> &'static str {
    match r {
        ResolutionPreset::P360 => "360p",
        ResolutionPreset::P540 => "540p",
        ResolutionPreset::P720 => "720p",
        ResolutionPreset::P1080 => "1080p",
    }
}

fn resolucion_de(t: &str) -> Option<ResolutionPreset> {
    match t {
        "360p" => Some(ResolutionPreset::P360),
        "540p" => Some(ResolutionPreset::P540),
        "720p" => Some(ResolutionPreset::P720),
        "1080p" => Some(ResolutionPreset::P1080),
        _ => None,
    }
}

fn fps_de(n: f64) -> Option<FpsPreset> {
    if n == 30.0 {
        Some(FpsPreset::Fps30)
    } else if n == 60.0 {
        Some(FpsPreset::Fps60)
    } else {
        None
    }
}

fn codec_txt(c: Codec) -> &'static str {
    match c {
        Codec::H264 => "h264",
        Codec::H265 => "hevc",
        Codec::H265Hdr => "hevc_hdr",
    }
}

fn codec_de(t: &str) -> Option<Codec> {
    match t {
        "h264" => Some(Codec::H264),
        "hevc" => Some(Codec::H265),
        "hevc_hdr" => Some(Codec::H265Hdr),
        _ => None,
    }
}

fn num(v: &Valor) -> f64 {
    match v {
        Valor::Num(n) => *n,
        _ => 0.0,
    }
}

fn texto(v: &Valor) -> &str {
    match v {
        Valor::Texto(t) => t,
        _ => "",
    }
}

fn booleano(v: &Valor) -> bool {
    matches!(v, Valor::Bool(true))
}

macro_rules! clave_resolucion {
    ($id:expr, $get:ident, $set:ident) => {
        Clave {
            id: $id,
            tipo: Tipo::Resolucion,
            leer: |s| Valor::Texto(resolucion_txt(s.$get()).to_owned()),
            escribir: |s, v| {
                if let Some(r) = resolucion_de(texto(v)) {
                    s.$set(r);
                }
            },
        }
    };
}

macro_rules! clave_fps {
    ($id:expr, $get:ident, $set:ident) => {
        Clave {
            id: $id,
            tipo: Tipo::Fps,
            leer: |s| Valor::Num(s.$get() as i32 as f64),
            escribir: |s, v| {
                if let Some(f) = fps_de(num(v)) {
                    s.$set(f);
                }
            },
        }
    };
}

macro_rules! clave_codec {
    ($id:expr, $get:ident, $set:ident) => {
        Clave {
            id: $id,
            tipo: Tipo::Codec,
            leer: |s| Valor::Texto(codec_txt(s.$get()).to_owned()),
            escribir: |s, v| {
                if let Some(c) = codec_de(texto(v)) {
                    s.$set(c);
                }
            },
        }
    };
}

macro_rules! clave_tasa {
    ($id:expr, $get:ident, $set:ident) => {
        Clave {
            id: $id,
            tipo: Tipo::Tasa,
            leer: |s| Valor::Num(s.$get() as f64),
            escribir: |s, v| s.$set(num(v) as u64),
        }
    };
}

macro_rules! clave_num {
    ($id:expr, $min:expr, $max:expr, $get:ident, $set:ident) => {
        Clave {
            id: $id,
            tipo: Tipo::Rango($min, $max),
            leer: |s| Valor::Num(s.$get()),
            escribir: |s, v| s.$set(num(v)),
        }
    };
}

macro_rules! clave_bool {
    ($id:expr, $get:ident, $set:ident) => {
        Clave {
            id: $id,
            tipo: Tipo::Bool,
            leer: |s| Valor::Bool(s.$get()),
            escribir: |s, v| s.$set(booleano(v)),
        }
    };
}

macro_rules! clave_opcion {
    ($id:expr, $lista:expr, $get:ident, $set:ident) => {
        Clave {
            id: $id,
            tipo: Tipo::Opcion($lista),
            leer: |s| Valor::Texto(opcion($lista, &s.$get()).to_owned()),
            escribir: |s, v| s.$set(texto(v).to_owned()),
        }
    };
}

/// Every key a preset carries, in file order. The ranges are the Settings sliders.
pub const CLAVES: &[Clave] = &[
    clave_resolucion!(
        "stream.home.ps5.resolution",
        resolution_local_ps5,
        set_resolution_local_ps5
    ),
    clave_fps!("stream.home.ps5.fps", fps_local_ps5, set_fps_local_ps5),
    clave_codec!(
        "stream.home.ps5.codec",
        codec_local_ps5,
        set_codec_local_ps5
    ),
    clave_tasa!(
        "stream.home.ps5.bitrate",
        bitrate_local_ps5,
        set_bitrate_local_ps5
    ),
    clave_resolucion!(
        "stream.home.ps4.resolution",
        resolution_local_ps4,
        set_resolution_local_ps4
    ),
    clave_fps!("stream.home.ps4.fps", fps_local_ps4, set_fps_local_ps4),
    clave_tasa!(
        "stream.home.ps4.bitrate",
        bitrate_local_ps4,
        set_bitrate_local_ps4
    ),
    clave_resolucion!(
        "stream.away.ps5.resolution",
        resolution_remote_ps5,
        set_resolution_remote_ps5
    ),
    clave_fps!("stream.away.ps5.fps", fps_remote_ps5, set_fps_remote_ps5),
    clave_codec!(
        "stream.away.ps5.codec",
        codec_remote_ps5,
        set_codec_remote_ps5
    ),
    clave_tasa!(
        "stream.away.ps5.bitrate",
        bitrate_remote_ps5,
        set_bitrate_remote_ps5
    ),
    clave_resolucion!(
        "stream.away.ps4.resolution",
        resolution_remote_ps4,
        set_resolution_remote_ps4
    ),
    clave_fps!("stream.away.ps4.fps", fps_remote_ps4, set_fps_remote_ps4),
    clave_tasa!(
        "stream.away.ps4.bitrate",
        bitrate_remote_ps4,
        set_bitrate_remote_ps4
    ),
    clave_bool!("stream.vsync", vsync_enabled, set_vsync_enabled),
    clave_num!(
        "picture.brightness",
        -0.5,
        0.5,
        plus_brillo,
        set_plus_brillo
    ),
    clave_num!(
        "picture.contrast",
        0.5,
        1.5,
        plus_contraste,
        set_plus_contraste
    ),
    clave_num!("picture.gamma", 0.5, 2.0, plus_gamma, set_plus_gamma),
    clave_num!(
        "picture.saturation",
        0.0,
        2.0,
        plus_saturacion,
        set_plus_saturacion
    ),
    clave_num!(
        "picture.temperature",
        -1.0,
        1.0,
        plus_temperatura,
        set_plus_temperatura
    ),
    Clave {
        id: "picture.sharpening",
        tipo: Tipo::Rango(0.0, 1.0),
        leer: |s| Valor::Num(nitidez_efectiva(s)),
        escribir: |s, v| poner_nitidez(s, num(v)),
    },
    clave_num!("picture.vibrance", 0.0, 1.0, plus_viveza, set_plus_viveza),
    clave_bool!("picture.fxaa", plus_fxaa, set_plus_fxaa),
    clave_bool!(
        "picture.integer_scaling",
        plus_visor_entero,
        set_plus_visor_entero
    ),
    clave_opcion!(
        "viewer.retro_filter",
        FILTROS_RETRO,
        plus_visor_retro,
        set_plus_visor_retro
    ),
    clave_opcion!(
        "viewer.game_lines",
        LINEAS_RETRO,
        plus_visor_retro_lineas,
        set_plus_visor_retro_lineas
    ),
    clave_opcion!("viewer.shape", FORMAS, plus_visor_forma, set_plus_visor_forma),
    clave_bool!(
        "viewer.deinterlace",
        plus_visor_desentrelazar,
        set_plus_visor_desentrelazar
    ),
];

fn clave(id: &str) -> Option<&'static Clave> {
    CLAVES.iter().find(|c| c.id == id)
}

// ---------------------------------------------------------------------------
// The user's presets
// ---------------------------------------------------------------------------

/// Version of the file format.
pub const FORMATO: i64 = 1;
/// Longest name, in characters.
pub const NOMBRE_MAX: usize = 60;
/// Biggest file accepted on import (a full preset is about 1.5 KB).
pub const TAM_MAX: u64 = 64 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("not a valid TOML file: {0}")]
    Toml(String),
    #[error("the file is too big for a preset")]
    Grande,
    #[error("the preset was made by a newer version (format {0})")]
    FormatoNuevo(i64),
    #[error("the preset has no name")]
    SinNombre,
    #[error("the preset has no settings")]
    Vacio,
}

/// A saved preset: its name and the values of the keys it carries.
#[derive(Clone, Debug, PartialEq)]
pub struct Propio {
    pub nombre: String,
    pub valores: BTreeMap<String, Valor>,
}

/// Trims a name, drops control characters and cuts it to [`NOMBRE_MAX`] characters.
pub fn limpiar_nombre(nombre: &str) -> String {
    let limpio: String = nombre
        .chars()
        .filter(|c| !c.is_control())
        .take(NOMBRE_MAX)
        .collect();
    limpio.trim().to_owned()
}

impl Propio {
    /// The current settings, every key.
    pub fn de_ajustes(nombre: &str, s: &Settings) -> Self {
        Self {
            nombre: limpiar_nombre(nombre),
            valores: CLAVES
                .iter()
                .map(|c| (c.id.to_owned(), (c.leer)(s)))
                .collect(),
        }
    }

    /// Writes the preset's values; returns how many keys it wrote.
    pub fn aplicar(&self, s: &mut Settings) -> usize {
        let mut n = 0;
        for (id, v) in &self.valores {
            if let Some(c) = clave(id) {
                if c.tipo.acepta(v) {
                    (c.escribir)(s, v);
                    n += 1;
                }
            }
        }
        n
    }

    /// Do the settings now match this preset?
    pub fn coincide(&self, s: &Settings) -> bool {
        self.valores.iter().all(|(id, v)| match clave(id) {
            Some(c) => match ((c.leer)(s), v) {
                (Valor::Num(a), Valor::Num(b)) => (a - b).abs() < 0.001,
                (a, b) => &a == b,
            },
            None => true,
        })
    }

    /// The file: a header comment, then `format`, `name` and the `[settings]` table.
    pub fn a_toml(&self) -> String {
        let mut ajustes = toml::Table::new();
        for (id, v) in &self.valores {
            let valor = match v {
                Valor::Bool(b) => toml::Value::Boolean(*b),
                // Whole numbers (fps, kbps) as integers, so the file reads naturally.
                Valor::Num(n) if n.fract() == 0.0 && n.abs() < 1e12 => {
                    toml::Value::Integer(*n as i64)
                }
                Valor::Num(n) => toml::Value::Float((n * 1000.0).round() / 1000.0),
                Valor::Texto(t) => toml::Value::String(t.clone()),
            };
            ajustes.insert(id.clone(), valor);
        }
        let mut raiz = toml::Table::new();
        raiz.insert("format".into(), toml::Value::Integer(FORMATO));
        raiz.insert("name".into(), toml::Value::String(self.nombre.clone()));
        raiz.insert("settings".into(), toml::Value::Table(ajustes));
        let cuerpo = toml::to_string(&raiz).unwrap_or_default();
        format!(
            "# Axolot settings preset. To use it: Settings > Stream > Your presets > Import.\n{cuerpo}"
        )
    }

    /// Reads a preset file. Unknown keys and values out of range are skipped; the second
    /// number says how many were skipped.
    pub fn de_toml(texto: &str) -> Result<(Self, usize), Error> {
        let raiz: toml::Table = texto
            .parse()
            .map_err(|e: toml::de::Error| Error::Toml(e.message().to_owned()))?;
        match raiz.get("format") {
            Some(toml::Value::Integer(f)) if *f > FORMATO => return Err(Error::FormatoNuevo(*f)),
            _ => {}
        }
        let nombre = raiz
            .get("name")
            .and_then(toml::Value::as_str)
            .map(limpiar_nombre)
            .unwrap_or_default();
        if nombre.is_empty() {
            return Err(Error::SinNombre);
        }
        let mut valores = BTreeMap::new();
        let mut saltados = 0;
        if let Some(ajustes) = raiz.get("settings").and_then(toml::Value::as_table) {
            for (id, v) in ajustes {
                let valor = match v {
                    toml::Value::Boolean(b) => Valor::Bool(*b),
                    toml::Value::Integer(i) => Valor::Num(*i as f64),
                    toml::Value::Float(f) => Valor::Num(*f),
                    toml::Value::String(t) => Valor::Texto(t.clone()),
                    _ => {
                        saltados += 1;
                        continue;
                    }
                };
                match clave(id) {
                    Some(c) if c.tipo.acepta(&valor) => {
                        valores.insert(id.clone(), valor);
                    }
                    _ => saltados += 1,
                }
            }
        }
        if valores.is_empty() {
            return Err(Error::Vacio);
        }
        Ok((Self { nombre, valores }, saltados))
    }
}

/// `<settings folder>/presets`.
pub fn carpeta(s: &Settings) -> PathBuf {
    s.paths().base.join("presets")
}

/// The saved presets, by name. Files that can't be read are skipped (and logged).
pub fn listar(carpeta: &Path) -> Vec<(PathBuf, Propio)> {
    let Ok(dir) = std::fs::read_dir(carpeta) else {
        return Vec::new();
    };
    let mut todos: Vec<(PathBuf, Propio)> = dir
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("toml"))
        })
        .filter_map(|p| match leer(&p) {
            Ok((propio, _)) => Some((p, propio)),
            Err(e) => {
                tracing::warn!("presets: skipped {}: {e}", p.display());
                None
            }
        })
        .collect();
    todos.sort_by_key(|(_, p)| p.nombre.to_lowercase());
    todos
}

/// Reads a preset file (with the size limit).
pub fn leer(ruta: &Path) -> Result<(Propio, usize), Error> {
    if std::fs::metadata(ruta)?.len() > TAM_MAX {
        return Err(Error::Grande);
    }
    Propio::de_toml(&std::fs::read_to_string(ruta)?)
}

/// A file name from the preset name: lowercase letters and digits, dashes between words.
fn archivo_de(nombre: &str) -> String {
    let mut base = String::new();
    for c in nombre.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            base.push(c);
        } else if !base.ends_with('-') && !base.is_empty() {
            base.push('-');
        }
    }
    let base = base
        .trim_end_matches('-')
        .chars()
        .take(40)
        .collect::<String>();
    if base.is_empty() {
        "preset".to_owned()
    } else {
        base
    }
}

/// Saves a new preset in the folder, without replacing another one (`name-2.toml`…).
pub fn guardar(carpeta: &Path, p: &Propio) -> Result<PathBuf, Error> {
    std::fs::create_dir_all(carpeta)?;
    let base = archivo_de(&p.nombre);
    let texto = p.a_toml();
    for n in 1..1000 {
        let nombre = if n == 1 {
            format!("{base}.toml")
        } else {
            format!("{base}-{n}.toml")
        };
        let ruta = carpeta.join(nombre);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&ruta)
        {
            Ok(mut f) => {
                use std::io::Write;
                f.write_all(texto.as_bytes())?;
                return Ok(ruta);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "too many presets with that name",
    )
    .into())
}

/// Deletes a saved preset (only files inside the presets folder).
pub fn borrar(carpeta: &Path, ruta: &Path) -> Result<(), Error> {
    let dentro = ruta.parent().is_some_and(|p| p == carpeta)
        && ruta
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("toml"));
    if !dentro {
        return Err(
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a saved preset").into(),
        );
    }
    std::fs::remove_file(ruta)?;
    Ok(())
}

/// Imports a file someone shared: reads it, checks it and saves a clean copy (only the known
/// keys) in the folder. Returns the copy, the preset and how many entries were skipped.
pub fn importar(carpeta: &Path, origen: &Path) -> Result<(PathBuf, Propio, usize), Error> {
    let (p, saltados) = leer(origen)?;
    let ruta = guardar(carpeta, &p)?;
    Ok((ruta, p, saltados))
}

/// Writes a preset where the user chose (export).
pub fn exportar(p: &Propio, destino: &Path) -> Result<(), Error> {
    std::fs::write(destino, p.a_toml())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::SettingsPaths;

    fn ajustes(nombre: &str) -> (Settings, PathBuf) {
        let base =
            std::env::temp_dir().join(format!("axolot-presets-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let s = Settings::open_at(SettingsPaths {
            base: base.clone(),
            settings: base.join("settings.ini"),
            default_settings: base.join("settings.ini"),
            placebo: base.join("placebo_render_params.ini"),
        })
        .unwrap();
        (s, base)
    }

    #[test]
    fn los_presets_de_imagen_se_reconocen() {
        let (mut s, base) = ajustes("imagen");
        assert_eq!(
            imagen_actual(&s),
            Some(Imagen::Natural),
            "the defaults are Natural"
        );
        for p in Imagen::TODOS {
            aplicar_imagen(&mut s, p);
            assert_eq!(imagen_actual(&s), Some(p));
            assert_eq!(Imagen::de_id(p.id()), Some(p));
        }
        // Pixel perfect turns sharpening off through the upscaler switch.
        aplicar_imagen(&mut s, Imagen::PixelPerfecto);
        assert_eq!(s.plus_upscaler(), "off");
        assert!(s.plus_visor_entero());
        assert_eq!(s.plus_visor_retro(), "off");
        // Retro CRT turns the viewer's CRT filter on; another filter is a change by hand.
        aplicar_imagen(&mut s, Imagen::RetroCrt);
        assert_eq!(s.plus_visor_retro(), "crt");
        assert!(!s.plus_visor_entero());
        s.set_plus_visor_retro("pvm".into());
        assert_eq!(imagen_actual(&s), None);
        aplicar_imagen(&mut s, Imagen::Natural);
        assert_eq!(s.plus_visor_retro(), "off");
        s.set_plus_saturacion(1.5);
        assert_eq!(imagen_actual(&s), None);
        aplicar_imagen(&mut s, Imagen::Vivo);
        s.set_plus_lut("look.cube".into());
        assert_eq!(imagen_actual(&s), None, "a LUT is a change by hand");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn un_preset_va_y_vuelve_por_el_archivo() {
        let (mut s, base) = ajustes("ida-vuelta");
        s.set_resolution_local_ps5(ResolutionPreset::P720);
        s.set_bitrate_remote_ps5(12_000);
        s.set_codec_local_ps5(Codec::H265Hdr);
        s.set_plus_saturacion(1.25);
        s.set_plus_fxaa(true);
        let p = Propio::de_ajustes("  Mi preset\u{7}  ", &s);
        assert_eq!(p.nombre, "Mi preset");
        assert_eq!(p.valores.len(), CLAVES.len());
        let texto = p.a_toml();
        assert!(texto.starts_with("# Axolot settings preset."));
        assert!(
            texto.contains("\"stream.home.ps5.resolution\" = \"720p\""),
            "{texto}"
        );
        assert!(
            texto.contains("\"stream.away.ps5.bitrate\" = 12000"),
            "{texto}"
        );
        let (leido, saltados) = Propio::de_toml(&texto).unwrap();
        assert_eq!(saltados, 0);
        assert_eq!(leido, p);

        // Applied to fresh settings, the stream and the picture come back.
        let (mut otro, base2) = ajustes("ida-vuelta-2");
        assert!(!leido.coincide(&otro));
        assert_eq!(leido.aplicar(&mut otro), CLAVES.len());
        assert!(leido.coincide(&otro));
        assert_eq!(otro.resolution_local_ps5(), ResolutionPreset::P720);
        assert_eq!(otro.codec_local_ps5(), Codec::H265Hdr);
        assert!((otro.plus_saturacion() - 1.25).abs() < 1e-9);
        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_dir_all(&base2);
    }

    #[test]
    fn un_archivo_ajeno_solo_trae_claves_conocidas() {
        let texto = r#"
format = 1
name = "De un amigo"
[settings]
"picture.saturation" = 1.4
"picture.gamma" = 9.0
"stream.home.ps5.fps" = 45
"stream.home.ps5.codec" = "av1"
"stream.home.ps5.bitrate" = 20000
"plus/control_token" = "abc"
"plus/lut" = "C:/x.cube"
"stream.vsync" = "yes"
"#;
        let (p, saltados) = Propio::de_toml(texto).unwrap();
        assert_eq!(p.nombre, "De un amigo");
        assert_eq!(saltados, 6);
        assert_eq!(p.valores.len(), 2);
        assert_eq!(p.valores["picture.saturation"], Valor::Num(1.4));
        assert_eq!(p.valores["stream.home.ps5.bitrate"], Valor::Num(20_000.0));

        assert!(matches!(
            Propio::de_toml("name = \"x\"\n"),
            Err(Error::Vacio)
        ));
        assert!(matches!(
            Propio::de_toml("[settings]\n\"picture.fxaa\" = true\n"),
            Err(Error::SinNombre)
        ));
        assert!(matches!(
            Propio::de_toml("format = 2\nname = \"x\"\n"),
            Err(Error::FormatoNuevo(2))
        ));
        assert!(matches!(Propio::de_toml("name = "), Err(Error::Toml(_))));
    }

    #[test]
    fn guardar_listar_importar_y_borrar() {
        let (s, base) = ajustes("archivos");
        let dir = carpeta(&s);
        let p = Propio::de_ajustes("Noche de pelis / 4K!", &s);
        let a = guardar(&dir, &p).unwrap();
        let b = guardar(&dir, &p).unwrap();
        assert_eq!(a.file_name().unwrap(), "noche-de-pelis-4k.toml");
        assert_eq!(b.file_name().unwrap(), "noche-de-pelis-4k-2.toml");
        assert_eq!(archivo_de("   "), "preset");
        assert_eq!(archivo_de("Ñandú"), "and");

        // A shared file goes in as a clean copy.
        let ajeno = base.join("compartido.toml");
        std::fs::write(
            &ajeno,
            "name = \"Amigo\"\n[settings]\n\"picture.fxaa\" = true\n\"x\" = 1\n",
        )
        .unwrap();
        let (copia, importado, saltados) = importar(&dir, &ajeno).unwrap();
        assert_eq!((importado.nombre.as_str(), saltados), ("Amigo", 1));
        assert!(!std::fs::read_to_string(&copia).unwrap().contains("\"x\""));

        let nombres: Vec<String> = listar(&dir).into_iter().map(|(_, p)| p.nombre).collect();
        assert_eq!(
            nombres,
            ["Amigo", "Noche de pelis / 4K!", "Noche de pelis / 4K!"]
        );

        // Only files inside the folder can be deleted.
        assert!(borrar(&dir, &ajeno).is_err());
        borrar(&dir, &b).unwrap();
        assert_eq!(listar(&dir).len(), 2);

        // Big files are refused.
        std::fs::write(&ajeno, "#".repeat(TAM_MAX as usize + 1)).unwrap();
        assert!(matches!(leer(&ajeno), Err(Error::Grande)));
        let _ = std::fs::remove_dir_all(&base);
    }
}
