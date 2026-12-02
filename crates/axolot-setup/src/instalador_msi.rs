//! El instalador `.msi` de Axolot, escrito en Rust (sin WiX): la base de datos con el crate
//! `msi` y los archivos en un cabinet MSZIP con `cab`, metido dentro del `.msi`.
//!
//! Instala lo mismo que `axolot-setup.exe`, con acceso en el menú Inicio y, si se quiere, en el
//! escritorio. Es de doble propósito (`ALLUSERS=2`): **solo para mí** va a
//! `%LOCALAPPDATA%\Programs\Axolot` sin administrador; **todos los usuarios** va a
//! `C:\Program Files\Axolot` (Windows pide permiso) con la marca `todos-los-usuarios.txt`, así
//! cada usuario guarda lo suyo en `%APPDATA%\Axolot`. `data/` (ajustes, consolas, registros) no
//! es del `.msi`, así que actualizar o desinstalar no la borra.
//!
//! - **Actualizar**: cada versión es un producto nuevo con el mismo [`CODIGO_ACTUALIZACION`];
//!   `RemoveExistingProducts` quita la anterior antes de copiar la nueva. Una más vieja no se
//!   instala encima de una más nueva.
//! - **Con el `.exe`**: si Axolot ya está instalado con `axolot-setup.exe` (su entrada en
//!   «Aplicaciones instaladas»), el `.msi` no sigue y lo explica; el `.exe` hace lo mismo al
//!   revés (ver `sistema::msi_instalado`). Así nunca hay dos instalaciones en la misma carpeta.
//! - **Pantallas**: las de Windows Installer (tablas `Dialog` y `Control`) con imágenes de la
//!   marca, en los idiomas de la app (todos los que Windows puede pedir; el javanés no tiene
//!   LANGID). La base de datos va en UTF-8 (página de códigos 65001), así caben todas las
//!   escrituras en un solo `.msi` (con la marca de cadena multibyte que `msi.dll` espera, ver
//!   [`CADENA_MULTIBYTE`]). Cada texto es una propiedad por idioma (`T_LEMA.ja`); al abrir,
//!   `AX_IDIOMA` sale del idioma de la interfaz de Windows ([`LANGID_UI`], lo pone una DLL
//!   mínima: `crates/axolot-msi-ca`) con la misma regla que «Automático» en la app, `T_LEMA`
//!   pasa a valer `T_LEMA.ja` y las pantallas piden `[[T_LEMA]]`. Árabe, persa, urdu y hebreo
//!   van de derecha a izquierda (controles gemelos, ver `Pantallas::con_derecha_a_izquierda`).
//!   Ver docs/IDIOMAS.md.
//! - **Carpeta**: la elegida (en la pantalla o con `INSTALLDIR=…`) queda en el registro; las
//!   actualizaciones, las reparaciones y la desinstalación van a esa.
//! - **GUID**: salen de un hash (UUID v5) del contenido, así dos compilaciones iguales dan el
//!   mismo `.msi`.
//!
//! `axolot-setup.exe --empaquetar CARPETA --msi axolot-X.msi` lo arma (ver `main.rs`).

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Write};
use std::path::Path;
#[cfg(test)]
use std::path::PathBuf;

use msi::{Category, CodePage, Column, Insert, LanguageId, Package, PackageType, Value};
use sha1::{Digest, Sha1};

use crate::{marca, paquete};

/// Fijo para siempre: con él Windows sabe que cada `.msi` nuevo es Axolot.
pub const CODIGO_ACTUALIZACION: &str = "{3AD40FD2-D814-4622-B747-7E0581C6852E}";
/// Espacio de nombres de los UUID v5 de este instalador.
const ESPACIO: [u8; 16] = [
    0x60, 0x1F, 0xFA, 0xEB, 0xCD, 0xF1, 0x4A, 0x7E, 0xB5, 0x6B, 0xEF, 0x2F, 0x48, 0xB9, 0xD4,
    0x9F,
];
/// El cabinet dentro del `.msi`.
const CABINET: &str = "axolot.cab";
/// Windows Installer 5.0 (Windows 7 en adelante).
const VERSION_MINIMA: i32 = 500;
/// Imágenes de las pantallas (las medidas que usa todo el mundo: 493 × 312 y 493 × 58 px).
const FONDO: &str = "AxFondo";
const FONDO_BIENVENIDA: &str = "AxFondoBienvenida";
const BANNER: &str = "AxBanner";
const ICONO: &str = "axolot.ico";

/// Quién es el producto. [`Identidad::axolot`] es el de verdad; las pruebas usan otra para no
/// tocar la instalación de quien las corre (otro nombre, otra clave y otros accesos).
#[derive(Debug, Clone)]
pub struct Identidad {
    pub nombre: String,
    pub codigo_actualizacion: String,
    /// Clave (HKMU: HKCU o HKLM según el modo) donde el `.msi` deja sus marcas (acceso del
    /// escritorio, versión, carpeta).
    pub clave: String,
    /// La entrada de «Aplicaciones instaladas» del `.exe` (si existe, el `.msi` no sigue).
    pub clave_exe: String,
    /// Nombre de los accesos directos (sin `.lnk`).
    pub acceso: String,
    /// Carpeta de instalación dentro de `%LOCALAPPDATA%\Programs` o de Archivos de programa.
    pub carpeta: String,
}

impl Identidad {
    pub fn axolot() -> Self {
        Identidad {
            nombre: "Axolot".into(),
            codigo_actualizacion: CODIGO_ACTUALIZACION.into(),
            clave: r"Software\Axolot\Instalacion".into(),
            clave_exe: crate::sistema::CLAVE_DESINSTALAR.into(),
            acceso: "Axolot".into(),
            carpeta: "Axolot".into(),
        }
    }

    /// Para las pruebas: no choca con Axolot instalado.
    pub fn prueba(sufijo: &str) -> Self {
        let codigo = guid(uuid_v5(&format!("prueba:{sufijo}")));
        Identidad {
            nombre: format!("Axolot Prueba {sufijo}"),
            codigo_actualizacion: codigo,
            clave: format!(r"Software\AxolotPrueba\{sufijo}"),
            clave_exe: format!(r"{}Prueba-{sufijo}", crate::sistema::CLAVE_DESINSTALAR),
            acceso: format!("Axolot Prueba {sufijo}"),
            carpeta: format!("AxolotPrueba-{sufijo}"),
        }
    }
}

/// Lo que dice `armar` al terminar.
#[derive(Debug)]
pub struct Resumen {
    pub archivos: usize,
    pub bytes: u64,
    pub largo: u64,
    pub codigo_producto: String,
}

/// UUID v5 (RFC 4122, SHA-1) de `nombre` en [`ESPACIO`].
fn uuid_v5(nombre: &str) -> [u8; 16] {
    let mut h = Sha1::new();
    h.update(ESPACIO);
    h.update(nombre.as_bytes());
    let d = h.finalize();
    let mut b = [0u8; 16];
    b.copy_from_slice(&d[..16]);
    b[6] = (b[6] & 0x0F) | 0x50;
    b[8] = (b[8] & 0x3F) | 0x80;
    b
}

/// `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}` en mayúsculas, como lo quiere Windows Installer.
fn guid(b: [u8; 16]) -> String {
    format!("{{{}}}", uuid::Uuid::from_bytes(b).hyphenated()).to_uppercase()
}

// ------------------------------------------------------------------------------------------
// Archivos y carpetas
// ------------------------------------------------------------------------------------------

/// Un archivo del paquete.
#[derive(Debug)]
struct Archivo {
    /// Ruta relativa con `/`.
    rel: String,
    /// Clave en la tabla File (y nombre dentro del cabinet).
    clave: String,
    componente: String,
    carpeta: String,
    nombre: String,
    largo: u64,
    version: Option<(String, Option<String>)>,
    /// Lo que lleva si no sale de la carpeta (la marca «para todos»).
    contenido: Option<&'static [u8]>,
}

/// ¿Sirve tal cual como nombre corto 8.3? (solo ASCII sencillo).
fn es_corto(nombre: &str) -> bool {
    let (base, ext) = match nombre.rsplit_once('.') {
        Some((b, e)) => (b, e),
        None => (nombre, ""),
    };
    let ok = |s: &str| s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    !base.is_empty() && base.len() <= 8 && ext.len() <= 3 && ok(base) && ok(ext)
}

/// `CORTO|largo` para las columnas de nombres (o el nombre solo si ya es 8.3).
fn nombre_msi(nombre: &str, n: usize) -> String {
    if es_corto(nombre) {
        return nombre.to_owned();
    }
    let ext: String = nombre
        .rsplit_once('.')
        .map(|(_, e)| e)
        .unwrap_or("")
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(3)
        .collect::<String>()
        .to_ascii_uppercase();
    let base = format!("AX{n:05}");
    if ext.is_empty() {
        format!("{base}|{nombre}")
    } else {
        format!("{base}.{ext}|{nombre}")
    }
}

/// Versión y idioma de un exe o dll (su VERSIONINFO), si tiene.
fn version_de(ruta: &Path) -> Option<(String, Option<String>)> {
    use windows::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
    };
    use windows::core::{HSTRING, w};
    let ext = ruta.extension()?.to_str()?.to_ascii_lowercase();
    if ext != "exe" && ext != "dll" {
        return None;
    }
    let h = HSTRING::from(ruta.as_os_str());
    // SAFETY: búfer del tamaño que pide Windows; los punteros que devuelve VerQueryValueW
    // apuntan dentro de `datos`, que vive hasta el final.
    unsafe {
        let n = GetFileVersionInfoSizeW(&h, None);
        if n == 0 {
            return None;
        }
        let mut datos = vec![0u8; n as usize];
        GetFileVersionInfoW(&h, None, n, datos.as_mut_ptr().cast()).ok()?;
        let mut p = std::ptr::null_mut();
        let mut largo = 0u32;
        if !VerQueryValueW(datos.as_ptr().cast(), w!("\\"), &mut p, &mut largo).as_bool()
            || (largo as usize) < std::mem::size_of::<VS_FIXEDFILEINFO>()
        {
            return None;
        }
        let f = &*(p as *const VS_FIXEDFILEINFO);
        if f.dwSignature != 0xFEEF04BD {
            return None;
        }
        let v = format!(
            "{}.{}.{}.{}",
            f.dwFileVersionMS >> 16,
            f.dwFileVersionMS & 0xFFFF,
            f.dwFileVersionLS >> 16,
            f.dwFileVersionLS & 0xFFFF
        );
        let mut idioma = None;
        if VerQueryValueW(
            datos.as_ptr().cast(),
            w!("\\VarFileInfo\\Translation"),
            &mut p,
            &mut largo,
        )
        .as_bool()
            && largo >= 4
        {
            let id = *(p as *const u16);
            idioma = Some(id.to_string());
        }
        Some((v, idioma))
    }
}

/// Las carpetas (relativas, con `/`) que hacen falta para `rutas`, de la más corta a la más
/// larga; `""` es la de instalación.
fn carpetas_de(rutas: &[String]) -> Vec<String> {
    let mut v = BTreeSet::new();
    v.insert(String::new());
    for r in rutas {
        let mut acum = String::new();
        let partes: Vec<&str> = r.split('/').collect();
        for p in &partes[..partes.len().saturating_sub(1)] {
            if !acum.is_empty() {
                acum.push('/');
            }
            acum.push_str(p);
            v.insert(acum.clone());
        }
    }
    let mut v: Vec<String> = v.into_iter().collect();
    v.sort_by_key(|c| (c.matches('/').count() + usize::from(!c.is_empty()), c.clone()));
    v
}

// ------------------------------------------------------------------------------------------
// Ayudas para las tablas
// ------------------------------------------------------------------------------------------

fn s(v: &str) -> Value {
    Value::Str(v.to_owned())
}

fn i(v: i32) -> Value {
    Value::Int(v)
}

fn nulo() -> Value {
    Value::Null
}

fn opt(v: Option<&str>) -> Value {
    v.map_or(Value::Null, s)
}

/// Columnas de texto: clave primaria, identificador, etc.
fn id(nombre: &str, largo: usize) -> Column {
    Column::build(nombre).id_string(largo)
}

fn id_pk(nombre: &str, largo: usize) -> Column {
    Column::build(nombre).primary_key().id_string(largo)
}

fn id_nulo(nombre: &str, largo: usize) -> Column {
    Column::build(nombre).nullable().id_string(largo)
}

fn cat(nombre: &str, c: Category, largo: usize) -> Column {
    Column::build(nombre).category(c).string(largo)
}

fn cat_nulo(nombre: &str, c: Category, largo: usize) -> Column {
    Column::build(nombre).nullable().category(c).string(largo)
}

fn loc_nulo(nombre: &str, c: Category, largo: usize) -> Column {
    Column::build(nombre)
        .nullable()
        .localizable()
        .category(c)
        .string(largo)
}

fn ent16(nombre: &str) -> Column {
    Column::build(nombre).int16()
}

fn ent16_nulo(nombre: &str) -> Column {
    Column::build(nombre).nullable().int16()
}

fn ent32(nombre: &str) -> Column {
    Column::build(nombre).int32()
}

fn ent32_nulo(nombre: &str) -> Column {
    Column::build(nombre).nullable().int32()
}

/// Las tablas que usa este `.msi`, con el esquema del SDK de Windows Installer.
fn crear_tablas<F: Read + Write + io::Seek>(p: &mut Package<F>) -> io::Result<()> {
    let secuencia = || {
        vec![
            id_pk("Action", 72),
            cat_nulo("Condition", Category::Condition, 255),
            ent16_nulo("Sequence"),
        ]
    };
    let tablas: Vec<(&str, Vec<Column>)> = vec![
        ("Property", vec![
            id_pk("Property", 72),
            Column::build("Value").localizable().text_string(0),
        ]),
        ("Directory", vec![
            id_pk("Directory", 72),
            id_nulo("Directory_Parent", 72),
            Column::build("DefaultDir").localizable().category(Category::DefaultDir).string(255),
        ]),
        ("Component", vec![
            id_pk("Component", 72),
            cat_nulo("ComponentId", Category::Guid, 38),
            id("Directory_", 72),
            ent16("Attributes"),
            cat_nulo("Condition", Category::Condition, 255),
            id_nulo("KeyPath", 72),
        ]),
        ("Feature", vec![
            id_pk("Feature", 38),
            id_nulo("Feature_Parent", 38),
            loc_nulo("Title", Category::Text, 64),
            loc_nulo("Description", Category::Text, 255),
            ent16_nulo("Display"),
            ent16("Level"),
            id_nulo("Directory_", 72),
            ent16("Attributes"),
        ]),
        ("FeatureComponents", vec![id_pk("Feature_", 38), id_pk("Component_", 72)]),
        ("File", vec![
            id_pk("File", 72),
            id("Component_", 72),
            Column::build("FileName").localizable().category(Category::Filename).string(255),
            ent32("FileSize"),
            cat_nulo("Version", Category::Version, 72),
            cat_nulo("Language", Category::Language, 20),
            ent16_nulo("Attributes"),
            ent32("Sequence"),
        ]),
        ("Media", vec![
            Column::build("DiskId").primary_key().int16(),
            ent32("LastSequence"),
            loc_nulo("DiskPrompt", Category::Text, 64),
            cat_nulo("Cabinet", Category::Cabinet, 255),
            cat_nulo("VolumeLabel", Category::Text, 32),
            cat_nulo("Source", Category::Property, 72),
        ]),
        ("Shortcut", vec![
            id_pk("Shortcut", 72),
            id("Directory_", 72),
            Column::build("Name").localizable().category(Category::Filename).string(128),
            id("Component_", 72),
            cat("Target", Category::Shortcut, 72),
            cat_nulo("Arguments", Category::Formatted, 255),
            loc_nulo("Description", Category::Text, 255),
            ent16_nulo("Hotkey"),
            id_nulo("Icon_", 72),
            ent16_nulo("IconIndex"),
            ent16_nulo("ShowCmd"),
            id_nulo("WkDir", 72),
            cat_nulo("DisplayResourceDLL", Category::Formatted, 255),
            ent32_nulo("DisplayResourceId"),
            cat_nulo("DescriptionResourceDLL", Category::Formatted, 255),
            ent32_nulo("DescriptionResourceId"),
        ]),
        ("Registry", vec![
            id_pk("Registry", 72),
            ent16("Root"),
            Column::build("Key").localizable().category(Category::RegPath).string(255),
            loc_nulo("Name", Category::Formatted, 255),
            loc_nulo("Value", Category::Formatted, 0),
            id("Component_", 72),
        ]),
        ("RemoveFile", vec![
            id_pk("FileKey", 72),
            id("Component_", 72),
            loc_nulo("FileName", Category::WildCardFilename, 255),
            id("DirProperty", 72),
            ent16("InstallMode"),
        ]),
        ("Icon", vec![id_pk("Name", 72), Column::build("Data").category(Category::Binary).binary()]),
        ("Binary", vec![id_pk("Name", 72), Column::build("Data").category(Category::Binary).binary()]),
        ("Upgrade", vec![
            Column::build("UpgradeCode").primary_key().category(Category::Guid).string(38),
            Column::build("VersionMin").primary_key().nullable().category(Category::Text).string(20),
            Column::build("VersionMax").primary_key().nullable().category(Category::Text).string(20),
            Column::build("Language").primary_key().nullable().category(Category::Language).string(255),
            Column::build("Attributes").primary_key().int32(),
            cat_nulo("Remove", Category::Formatted, 255),
            cat("ActionProperty", Category::UpperCase, 72),
        ]),
        ("AppSearch", vec![id_pk("Property", 72), id_pk("Signature_", 72)]),
        // Vacía, pero AppSearch la consulta siempre (sin ella, error 2228 al instalar).
        ("Signature", vec![
            id_pk("Signature", 72),
            cat("FileName", Category::Filename, 255),
            cat_nulo("MinVersion", Category::Text, 20),
            cat_nulo("MaxVersion", Category::Text, 20),
            ent32_nulo("MinSize"),
            ent32_nulo("MaxSize"),
            ent32_nulo("MinDate"),
            ent32_nulo("MaxDate"),
            cat_nulo("Languages", Category::Language, 255),
        ]),
        ("RegLocator", vec![
            id_pk("Signature_", 72),
            ent16("Root"),
            cat("Key", Category::RegPath, 255),
            cat_nulo("Name", Category::Formatted, 255),
            ent16_nulo("Type"),
        ]),
        ("LaunchCondition", vec![
            Column::build("Condition").primary_key().category(Category::Condition).string(255),
            Column::build("Description").localizable().category(Category::Formatted).string(255),
        ]),
        ("CustomAction", vec![
            id_pk("Action", 72),
            ent16("Type"),
            cat_nulo("Source", Category::CustomSource, 72),
            cat_nulo("Target", Category::Formatted, 255),
            ent32_nulo("ExtendedType"),
        ]),
        ("InstallExecuteSequence", secuencia()),
        ("InstallUISequence", secuencia()),
        ("AdminExecuteSequence", secuencia()),
        ("AdminUISequence", secuencia()),
        ("Dialog", vec![
            id_pk("Dialog", 72),
            ent16("HCentering"),
            ent16("VCentering"),
            ent16("Width"),
            ent16("Height"),
            ent32_nulo("Attributes"),
            loc_nulo("Title", Category::Formatted, 128),
            id("Control_First", 50),
            id_nulo("Control_Default", 50),
            id_nulo("Control_Cancel", 50),
        ]),
        ("Control", vec![
            id_pk("Dialog_", 72),
            id_pk("Control", 50),
            id("Type", 20),
            ent16("X"),
            ent16("Y"),
            ent16("Width"),
            ent16("Height"),
            ent32_nulo("Attributes"),
            id_nulo("Property", 72),
            loc_nulo("Text", Category::Formatted, 0),
            id_nulo("Control_Next", 50),
            loc_nulo("Help", Category::Text, 50),
        ]),
        ("ControlEvent", vec![
            id_pk("Dialog_", 72),
            id_pk("Control_", 50),
            Column::build("Event").primary_key().category(Category::Formatted).string(50),
            Column::build("Argument").primary_key().category(Category::Formatted).string(255),
            Column::build("Condition").primary_key().nullable().category(Category::Condition).string(255),
            ent16_nulo("Ordering"),
        ]),
        ("ControlCondition", vec![
            id_pk("Dialog_", 72),
            id_pk("Control_", 50),
            Column::build("Action")
                .primary_key()
                .enum_values(&["Default", "Disable", "Enable", "Hide", "Show"])
                .string(50),
            Column::build("Condition").primary_key().category(Category::Condition).string(255),
        ]),
        ("EventMapping", vec![
            id_pk("Dialog_", 72),
            id_pk("Control_", 50),
            id_pk("Event", 50),
            id("Attribute", 50),
        ]),
        ("TextStyle", vec![
            id_pk("TextStyle", 72),
            cat("FaceName", Category::Text, 32),
            ent16("Size"),
            ent32_nulo("Color"),
            ent16_nulo("StyleBits"),
        ]),
        ("CheckBox", vec![id_pk("Property", 72), cat_nulo("Value", Category::Formatted, 64)]),
        // Vacía: la llena Windows Installer con los programas abiertos (FilesInUse).
        ("ListBox", vec![
            id_pk("Property", 72),
            Column::build("Order").primary_key().int16(),
            Column::build("Value").primary_key().category(Category::Formatted).string(64),
            loc_nulo("Text", Category::Text, 64),
        ]),
        ("RadioButton", vec![
            id_pk("Property", 72),
            Column::build("Order").primary_key().int16(),
            cat("Value", Category::Formatted, 64),
            ent16("X"),
            ent16("Y"),
            ent16("Width"),
            ent16("Height"),
            loc_nulo("Text", Category::Formatted, 64),
            loc_nulo("Help", Category::Text, 50),
        ]),
    ];
    for (nombre, columnas) in tablas {
        p.create_table(nombre, columnas)?;
    }
    Ok(())
}

// ------------------------------------------------------------------------------------------
// Textos
// ------------------------------------------------------------------------------------------

/// Propiedad del `.msi` → clave de traducción. Las pantallas los usan como `[T_…]`.
pub const TEXTOS: &[(&str, &str)] = &[
    ("T_INSTALAR_TITULO", "setup.install_heading"),
    ("T_LEMA", "setup.tagline"),
    ("T_BIENVENIDA", "msi.welcome_body"),
    ("T_CARPETA", "msi.folder"),
    ("T_ESCRITORIO", "setup.desktop"),
    ("T_ACTUALIZAR_SOLO", "setup.auto_update"),
    ("T_INSTALAR", "setup.install"),
    ("T_CANCELAR", "common.cancel"),
    ("T_OK", "common.ok"),
    ("T_TERMINAR", "msi.finish"),
    ("T_INSTALANDO", "setup.installing_heading"),
    ("T_REPARANDO", "msi.repairing_heading"),
    ("T_QUITANDO", "msi.removing_heading"),
    ("T_ESPERA", "msi.progress_body"),
    ("T_LISTO", "setup.done_heading"),
    ("T_LISTO_CUERPO", "setup.done_body"),
    ("T_ABRIR_AHORA", "msi.open_now"),
    ("T_QUITADO", "setup.uninstalled_heading"),
    ("T_QUITADO_CUERPO", "msi.removed_body"),
    ("T_MANT_TITULO", "msi.maintenance_heading"),
    ("T_MANT_CUERPO", "msi.maintenance_body"),
    ("T_REPARAR", "msi.repair"),
    ("T_QUITAR", "msi.remove"),
    ("T_CANCELADO", "msi.cancelled_heading"),
    ("T_CANCELADO_CUERPO", "msi.cancelled_body"),
    ("T_FALLO", "setup.failed_heading"),
    ("T_FALLO_CUERPO", "msi.failed_body"),
    ("T_PREGUNTA", "msi.cancel_question"),
    ("T_SI", "msi.yes"),
    ("T_NO", "msi.no"),
    ("T_EN_USO", "setup.close_axolot_heading"),
    ("T_EN_USO_CUERPO", "msi.files_in_use_body"),
    ("T_REINTENTAR", "setup.retry"),
    ("T_SEGUIR", "msi.ignore"),
    ("T_SALIR", "msi.exit_installer"),
    ("T_EXE", "msi.exe_installed"),
    ("T_NUEVA", "msi.newer_installed"),
    ("T_WINDOWS", "msi.windows_old"),
    ("T_ALCANCE", "setup.scope_heading"),
    ("T_SOLO_YO", "setup.scope_me"),
    ("T_SOLO_YO_NOTA", "setup.scope_me_note"),
    ("T_TODOS", "setup.scope_all"),
    ("T_TODOS_NOTA", "setup.scope_all_note"),
    ("T_YA_USUARIO", "msi.installed_for_me"),
    ("T_YA_TODOS", "msi.installed_for_all"),
];

fn idioma(codigo: &str) -> &'static chiaki_i18n::Idioma {
    let v = chiaki_i18n::idiomas();
    &v[chiaki_i18n::mejor(codigo)]
}

/// Lo que va detrás del nombre de cada texto para un idioma: el código sin guiones
/// (`T_LEMA.es419`), porque el nombre de una propiedad no los admite.
fn sufijo(codigo: &str) -> String {
    codigo.replace('-', "")
}

/// Cómo piden las pantallas un texto: `[T_LEMA]` → `[[T_LEMA]]`. `T_LEMA` guarda el nombre de
/// la propiedad con el texto en el idioma elegido (`T_LEMA.ja`) y Windows Installer resuelve
/// primero el de adentro. (`[T_LEMA.[AX_IDIOMA]]` también funciona, pero ICE03 no lo acepta.)
/// Lo demás queda igual.
fn localizar(texto: &str) -> String {
    let mut o = String::with_capacity(texto.len() + 8);
    let mut resto = texto;
    while let Some(n) = resto.find("[T_") {
        let tras = &resto[n..];
        let Some(fin) = tras.find(']') else { break };
        o.push_str(&resto[..n]);
        o.push('[');
        o.push_str(&tras[..=fin]);
        o.push(']');
        resto = &tras[fin + 1..];
    }
    o.push_str(resto);
    o
}

/// Los idiomas de la app que puede pedir Windows y sus LANGID: cada LANGID que Windows conoce
/// va al idioma que elegiría «Automático» con su nombre (`chiaki_i18n::mejor`: `es-ES` →
/// `es-419`, `pt-PT` → `pt-BR`, `zh-HK` → `zh-TW`); los que caen al inglés no están. El inglés
/// tampoco: es el de base. El javanés no tiene LANGID, así que no sale.
pub fn idiomas_windows() -> BTreeMap<&'static str, Vec<u16>> {
    use windows::Win32::Globalization::LCIDToLocaleName;
    const NOMBRES_NEUTROS: u32 = 0x0800_0000; // LOCALE_ALLOW_NEUTRAL_NAMES
    let v = chiaki_i18n::idiomas();
    let mut m: BTreeMap<&'static str, Vec<u16>> = BTreeMap::new();
    let mut buf = [0u16; 85];
    // LANGID: idioma primario en los 10 bits de abajo y subidioma en los 6 de arriba.
    for primario in 1u16..0x400 {
        for sub in 0u16..0x40 {
            let langid = primario | (sub << 10);
            // SAFETY: búfer local del tamaño máximo de un nombre de configuración regional.
            let n = unsafe { LCIDToLocaleName(u32::from(langid), Some(&mut buf), NOMBRES_NEUTROS) };
            if n <= 1 {
                continue;
            }
            let nombre = String::from_utf16_lossy(&buf[..n as usize - 1]);
            let i = chiaki_i18n::mejor(&nombre);
            if i != 0 {
                m.entry(v[i].id).or_default().push(langid);
            }
        }
    }
    for l in m.values_mut() {
        l.sort_unstable();
    }
    m
}

/// La propiedad con el LANGID del idioma de la interfaz de Windows: la pone la DLL
/// (`crates/axolot-msi-ca`) y, si no pudo, `[UserLanguageID]` (el formato regional, como antes).
/// Se puede pasar en la línea de comandos para elegir el idioma (`AX_LANGID_UI=1041`).
const LANGID_UI: &str = "AX_LANGID_UI";
/// La acción de la DLL: el mismo nombre para la acción, su fila en `Binary` y la función.
const ACCION_IDIOMA_UI: &str = "AxIdiomaInterfaz";
/// La DLL, compilada por build.rs (ver ahí y [`comprobar_accion`]).
const DLL_IDIOMA_UI: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/axolot_msi_ca.dll"));

/// The platform of the `.msi` and the machine of its custom action DLL: the ones axolot-setup
/// is built for (x64, or Arm64 for Windows on Arm).
#[cfg(not(target_arch = "aarch64"))]
pub(crate) const PLATAFORMA: (&str, u16) = ("x64", 0x8664);
#[cfg(target_arch = "aarch64")]
pub(crate) const PLATAFORMA: (&str, u16) = ("Arm64", 0xAA64);

/// Que la DLL de la acción sirva para este `.msi` ([`PLATAFORMA`]): un PE de esa máquina que es una
/// DLL y exporta [`ACCION_IDIOMA_UI`]. Windows Installer elige el proceso de las acciones por la
/// arquitectura de la DLL (SDK: «64-Bit Custom Actions»), así que una de 32 bits correría aparte
/// y una de ARM64 no correría en un PC x64.
fn comprobar_accion(dll: &[u8]) -> io::Result<()> {
    let mal = |que: &str| Err(io::Error::other(format!("the .msi custom action DLL is not usable: {que}")));
    let u16_en = |i: usize| dll.get(i..i + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let u32_en = |i: usize| dll.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    if dll.get(..2) != Some(b"MZ") {
        return mal("no MZ header");
    }
    let Some(pe) = u32_en(0x3C).map(|o| o as usize) else { return mal("truncated") };
    if dll.get(pe..pe + 4) != Some(b"PE\0\0") {
        return mal("no PE header");
    }
    let (plataforma, maquina) = PLATAFORMA;
    const ES_DLL: u16 = 0x2000;
    match (u16_en(pe + 4), u16_en(pe + 22)) {
        (Some(m), Some(c)) if m == maquina && c & ES_DLL != 0 => {}
        (Some(m), _) if m == maquina => return mal("not a DLL"),
        (m, _) => return mal(&format!("machine {:#06x}, the package is {plataforma}", m.unwrap_or_default())),
    }
    let entrada = format!("{ACCION_IDIOMA_UI}\0");
    if !dll.windows(entrada.len()).any(|w| w == entrada.as_bytes()) {
        return mal(&format!("{ACCION_IDIOMA_UI} is not exported"));
    }
    Ok(())
}

/// Condiciones `AX_LANGID_UI=…` para esos LANGID, en trozos que caben en una columna de 255.
fn condiciones_idioma(langids: &[u16]) -> Vec<String> {
    let mut trozos = Vec::new();
    let mut actual = String::new();
    for langid in langids {
        let parte = format!("{LANGID_UI}={langid}");
        if actual.len() + parte.len() + 4 > 255 {
            trozos.push(std::mem::take(&mut actual));
        }
        if !actual.is_empty() {
            actual.push_str(" OR ");
        }
        actual.push_str(&parte);
    }
    if !actual.is_empty() {
        trozos.push(actual);
    }
    trozos
}

// ------------------------------------------------------------------------------------------
// Imágenes
// ------------------------------------------------------------------------------------------

/// Un lienzo en BMP de 24 bits, que el control Bitmap de Windows Installer muestra en cualquier
/// Windows. Lo transparente queda blanco.
pub fn bmp(px: &resvg::tiny_skia::Pixmap) -> Vec<u8> {
    let (ancho, alto) = (px.width() as usize, px.height() as usize);
    let fila = (ancho * 3 + 3) & !3;
    let datos = fila * alto;
    let mut o = Vec::with_capacity(54 + datos);
    o.extend_from_slice(b"BM");
    o.extend_from_slice(&((54 + datos) as u32).to_le_bytes());
    o.extend_from_slice(&0u32.to_le_bytes());
    o.extend_from_slice(&54u32.to_le_bytes());
    // BITMAPINFOHEADER: de abajo hacia arriba, 24 bits, sin comprimir, 72 ppp.
    o.extend_from_slice(&40u32.to_le_bytes());
    o.extend_from_slice(&(ancho as i32).to_le_bytes());
    o.extend_from_slice(&(alto as i32).to_le_bytes());
    o.extend_from_slice(&1u16.to_le_bytes());
    o.extend_from_slice(&24u16.to_le_bytes());
    o.extend_from_slice(&0u32.to_le_bytes());
    o.extend_from_slice(&(datos as u32).to_le_bytes());
    o.extend_from_slice(&2835i32.to_le_bytes());
    o.extend_from_slice(&2835i32.to_le_bytes());
    o.extend_from_slice(&0u32.to_le_bytes());
    o.extend_from_slice(&0u32.to_le_bytes());
    let pixeles = px.pixels();
    for y in (0..alto).rev() {
        let inicio = o.len();
        for p in &pixeles[y * ancho..(y + 1) * ancho] {
            // Premultiplicado: sobre blanco es c + (255 - alfa).
            let falta = 255 - u16::from(p.alpha());
            let sobre = |c: u8| (u16::from(c) + falta).min(255) as u8;
            o.extend_from_slice(&[sobre(p.blue()), sobre(p.green()), sobre(p.red())]);
        }
        o.resize(inicio + fila, 0);
    }
    o
}

/// La tarjeta de «para quién» en la bienvenida, en unidades de pantalla (x, y, ancho, alto).
const TARJETA: (i32, i32, i32, i32) = (131, 98, 228, 90);
/// El gris con que Windows pinta el fondo de los botones de opción (COLOR_BTNFACE).
const GRIS_BOTONES: &str = "#F0F0F0";

/// El fondo de las pantallas grandes (493 × 312): el panel de la marca a la izquierda (el
/// ajolote y «Axolot» sobre el degradado de Vice) y blanco donde va el texto.
pub fn imagen_fondo() -> Result<Vec<u8>, String> {
    fondo_con(None)
}

/// El de la bienvenida: además, la tarjeta gris donde van los botones de opción.
pub fn imagen_fondo_bienvenida() -> Result<Vec<u8>, String> {
    fondo_con(Some(TARJETA))
}

/// La pantalla mide 370 × 234 unidades y el fondo, 493 × 312 píxeles.
fn a_pixeles((x, y, ancho, alto): (i32, i32, i32, i32)) -> (f32, f32, f32, f32) {
    let (fx, fy) = (493.0 / 370.0, 312.0 / 234.0);
    (x as f32 * fx, y as f32 * fy, ancho as f32 * fx, alto as f32 * fy)
}

fn fondo_con(tarjeta: Option<(i32, i32, i32, i32)>) -> Result<Vec<u8>, String> {
    use marca::vice;
    let tarjeta = tarjeta.map_or(String::new(), |t| {
        let (x, y, ancho, alto) = a_pixeles(t);
        format!(
            r##"<rect x="{x:.1}" y="{y:.1}" width="{ancho:.1}" height="{alto:.1}" rx="7" fill="{GRIS_BOTONES}" stroke="#E4DDEB" stroke-width="1"/>
<rect x="{x:.1}" y="{:.1}" width="3" height="{:.1}" rx="1.5" fill="{acento}"/>"##,
            y + 8.0,
            alto - 16.0,
            acento = marca::hex(vice::ACCENT),
        )
    });
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="493" height="312" viewBox="0 0 493 312">
<defs>
<linearGradient id="g" x1="0" y1="0" x2="0.55" y2="1"><stop offset="0" stop-color="#2B1660"/><stop offset="1" stop-color="{bg}"/></linearGradient>
<radialGradient id="r" cx="0.35" cy="0.3" r="0.75"><stop offset="0" stop-color="{acento}" stop-opacity="0.42"/><stop offset="1" stop-color="{acento}" stop-opacity="0"/></radialGradient>
<radialGradient id="r2" cx="0.9" cy="1" r="0.6"><stop offset="0" stop-color="{info}" stop-opacity="0.18"/><stop offset="1" stop-color="{info}" stop-opacity="0"/></radialGradient>
</defs>
<rect width="493" height="312" fill="#FFFFFF"/>
<rect width="164" height="312" fill="url(#g)"/>
<rect width="164" height="312" fill="url(#r)"/>
<rect width="164" height="312" fill="url(#r2)"/>
<rect x="164" width="3" height="312" fill="{acento}"/>
<text x="82" y="262" text-anchor="middle" font-family="Rubik" font-weight="700" font-size="27" fill="{texto}">Axolot</text>
<rect x="56" y="276" width="52" height="4" rx="2" fill="{acento}"/>
{tarjeta}
</svg>"##,
        bg = marca::hex(vice::BG),
        acento = marca::hex(vice::ACCENT),
        info = marca::hex(vice::INFO),
        texto = marca::hex(vice::TEXT),
    );
    let mut fondo = marca::dibujar(&svg, 493, 312)?;
    let ajolote = marca::dibujar(&marca::ajolote_svg(marca::Pose::Cuerpo), 140, 190)?;
    marca::pegar(&mut fondo, &ajolote, 12, 38);
    Ok(bmp(&fondo))
}

/// La franja de arriba de las demás pantallas (493 × 58): el degradado y la cabeza del ajolote
/// a la derecha. El título va encima en blanco.
pub fn imagen_banner() -> Result<Vec<u8>, String> {
    use marca::vice;
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="493" height="58" viewBox="0 0 493 58">
<defs>
<linearGradient id="g" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="{bg}"/><stop offset="1" stop-color="#2B1660"/></linearGradient>
<radialGradient id="r" cx="0.88" cy="0.5" r="0.35"><stop offset="0" stop-color="{acento}" stop-opacity="0.45"/><stop offset="1" stop-color="{acento}" stop-opacity="0"/></radialGradient>
</defs>
<rect width="493" height="58" fill="url(#g)"/>
<rect width="493" height="58" fill="url(#r)"/>
<rect y="55" width="493" height="3" fill="{acento}"/>
</svg>"##,
        bg = marca::hex(vice::BG),
        acento = marca::hex(vice::ACCENT),
    );
    let mut fondo = marca::dibujar(&svg, 493, 58)?;
    let cabeza = marca::dibujar(&marca::ajolote_svg(marca::Pose::Cabeza), 78, 52)?;
    marca::pegar(&mut fondo, &cabeza, 405, 2);
    Ok(bmp(&fondo))
}

// ------------------------------------------------------------------------------------------
// Pantallas
// ------------------------------------------------------------------------------------------

/// Atributos de los controles (SDK: «Control Attributes»).
const VISIBLE: i32 = 1;
const ACTIVO: i32 = 2;
const HUNDIDO: i32 = 4;
const TRANSPARENTE: i32 = 0x10000;
const SIN_PREFIJO: i32 = 0x20000;
const TEXTO: i32 = VISIBLE | ACTIVO | TRANSPARENTE | SIN_PREFIJO;
/// Texto que empieza oculto (lo muestra una condición).
const TEXTO_OCULTO: i32 = ACTIVO | TRANSPARENTE | SIN_PREFIJO;
const BOTON: i32 = VISIBLE | ACTIVO;
/// El escudo de UAC en un botón (Windows Installer 5).
const ESCUDO: i32 = 0x0080_0000;
/// De derecha a izquierda: orden de lectura RTL (RTLRO) y alineado a la derecha (RightAligned),
/// los dos que valen para Text, CheckBox y RadioButtonGroup. LeftScroll (0x80, el resto de
/// «BiDi») es solo para controles con barra de desplazamiento: en estos ICE45 lo marca.
const BIDI: i32 = 0x20 | 0x40;
/// La propiedad que vale «1» con un idioma de derecha a izquierda (árabe, persa, urdu, hebreo).
const RTL: &str = "AX_RTL";

/// Las filas de las tablas de pantallas, que se arman en orden.
#[derive(Default)]
struct Pantallas {
    dialogos: Vec<Vec<Value>>,
    controles: Vec<Vec<Value>>,
    eventos: Vec<Vec<Value>>,
    condiciones: Vec<Vec<Value>>,
    mapeos: Vec<Vec<Value>>,
    radios: Vec<Vec<Value>>,
}

impl Pantallas {
    #[allow(clippy::too_many_arguments)]
    fn dialogo(
        &mut self,
        nombre: &str,
        ancho: i32,
        alto: i32,
        atributos: i32,
        primero: &str,
        por_defecto: Option<&str>,
        cancelar: Option<&str>,
    ) {
        self.dialogos.push(vec![
            s(nombre),
            i(50),
            i(50),
            i(ancho),
            i(alto),
            i(atributos),
            s("[ProductName]"),
            s(primero),
            opt(por_defecto),
            opt(cancelar),
        ]);
    }

    #[allow(clippy::too_many_arguments)]
    fn control(
        &mut self,
        dialogo: &str,
        nombre: &str,
        tipo: &str,
        (x, y, ancho, alto): (i32, i32, i32, i32),
        atributos: i32,
        propiedad: Option<&str>,
        texto: Option<&str>,
        siguiente: Option<&str>,
    ) {
        self.controles.push(vec![
            s(dialogo),
            s(nombre),
            s(tipo),
            i(x),
            i(y),
            i(ancho),
            i(alto),
            i(atributos),
            opt(propiedad),
            opt(texto.map(localizar).as_deref()),
            opt(siguiente),
            nulo(),
        ]);
    }

    fn evento(&mut self, dialogo: &str, control: &str, evento: &str, arg: &str, cond: &str, orden: i32) {
        self.eventos.push(vec![s(dialogo), s(control), s(evento), s(arg), s(cond), i(orden)]);
    }

    /// Un botón de un RadioButtonGroup (posición relativa al grupo).
    fn radio(&mut self, propiedad: &str, orden: i32, valor: &str, (x, y, ancho, alto): (i32, i32, i32, i32), texto: &str) {
        self.radios.push(vec![s(propiedad), i(orden), s(valor), i(x), i(y), i(ancho), i(alto), s(&localizar(texto)), nulo()]);
    }

    fn condicion(&mut self, dialogo: &str, control: &str, accion: &str, cond: &str) {
        self.condiciones.push(vec![s(dialogo), s(control), s(accion), s(cond)]);
    }

    /// De derecha a izquierda: cada texto traducido (Text y CheckBox con `[[T_…]]`, y el
    /// RadioButtonGroup) tiene un gemelo `…R` en el mismo lugar con [`BIDI`]. Windows Installer
    /// no deja cambiar los atributos de un control con una condición, así que se ve uno u otro
    /// según [`RTL`]: el gemelo se muestra cuando se mostraría el original y el idioma es RTL.
    /// Los botones no lo necesitan (una o dos palabras, centradas) y las rutas tampoco (de
    /// derecha a izquierda se desordenan). Los atributos del diálogo solo espejan la barra de
    /// título, así que no se usan.
    fn con_derecha_a_izquierda(&mut self) {
        let cad = |v: &Value| v.as_str().unwrap_or_default().to_owned();
        let lleva = |f: &[Value]| match f[2].as_str() {
            Some("Text" | "CheckBox") => cad(&f[9]).contains("[[T_"),
            Some("RadioButtonGroup") => true,
            _ => false,
        };
        let controles = std::mem::take(&mut self.controles);
        let mut condiciones = std::mem::take(&mut self.condiciones);
        for mut fila in controles {
            if !lleva(&fila) {
                self.controles.push(fila);
                continue;
            }
            let (dlg, nombre) = (cad(&fila[0]), cad(&fila[1]));
            let gemelo = format!("{nombre}R");
            let atributos = fila[7].as_int().unwrap_or_default();
            // Cuándo se ve el original: lo dicen sus condiciones Show/Hide (o, sin ellas, si
            // empieza visible).
            let suyas = |c: &Vec<Value>| c[0].as_str() == Some(dlg.as_str()) && c[1].as_str() == Some(nombre.as_str());
            let de = |accion: &str| -> Vec<String> {
                condiciones
                    .iter()
                    .filter(|c| suyas(c) && c[2].as_str() == Some(accion))
                    .map(|c| format!("({})", c[3].as_str().unwrap_or_default()))
                    .collect()
            };
            let (mostrar, ocultar) = (de("Show").join(" OR "), de("Hide").join(" OR "));
            let visible = match (mostrar.is_empty(), ocultar.is_empty()) {
                (false, true) => Some(mostrar),
                (false, false) => Some(format!("({mostrar}) AND NOT ({ocultar})")),
                (true, false) => Some(format!("NOT ({ocultar})")),
                (true, true) if atributos & VISIBLE != 0 => None,
                (true, true) => Some("0".to_owned()),
            };
            let otras: Vec<(String, String)> = condiciones
                .iter()
                .filter(|c| suyas(c) && !matches!(c[2].as_str(), Some("Show" | "Hide")))
                .map(|c| (cad(&c[2]), cad(&c[3])))
                .collect();
            condiciones.retain(|c| !(suyas(c) && matches!(c[2].as_str(), Some("Show" | "Hide"))));
            for (control, cuando) in [(&nombre, format!("NOT {RTL}")), (&gemelo, RTL.to_owned())] {
                let si = match &visible {
                    Some(v) => format!("({v}) AND {cuando}"),
                    None => cuando,
                };
                condiciones.push(vec![s(&dlg), s(control), s("Show"), s(&si)]);
                condiciones.push(vec![s(&dlg), s(control), s("Hide"), s(&format!("NOT ({si})"))]);
            }
            for (accion, cuando) in otras {
                condiciones.push(vec![s(&dlg), s(&gemelo), s(&accion), s(&cuando)]);
            }
            // El gemelo empieza oculto, va justo después en el orden del tabulador y comparte la
            // propiedad (una casilla o los botones de opción).
            let mut otro = fila.clone();
            otro[1] = s(&gemelo);
            otro[7] = i((atributos & !VISIBLE) | BIDI);
            if fila[10].as_str().is_some() {
                fila[10] = s(&gemelo);
            }
            self.controles.push(fila);
            self.controles.push(otro);
        }
        self.condiciones = condiciones;
    }

    /// Fondo grande, línea y la franja de botones (pantallas grandes).
    fn grande(&mut self, dlg: &str) {
        self.control(dlg, "AAFondo", "Bitmap", (0, 0, 370, 234), VISIBLE, None, Some(FONDO), None);
        self.control(dlg, "Linea", "Line", (0, 234, 370, 0), VISIBLE, None, None, None);
    }

    /// Franja de arriba con título (pantallas chicas).
    fn con_banner(&mut self, dlg: &str) {
        self.control(dlg, "AABanner", "Bitmap", (0, 0, 370, 44), VISIBLE, None, Some(BANNER), None);
        self.control(dlg, "LineaArriba", "Line", (0, 44, 370, 0), VISIBLE, None, None, None);
        self.control(dlg, "Linea", "Line", (0, 234, 370, 0), VISIBLE, None, None, None);
    }

    /// Título y cuerpo en la parte blanca de una pantalla grande.
    fn titulo_y_cuerpo(&mut self, dlg: &str, nombre: &str, titulo: &str, cuerpo: &str, oculto: bool) {
        let a = if oculto { TEXTO_OCULTO } else { TEXTO };
        let t = format!("{{\\AxTitulo}}[{titulo}]");
        let c = format!("[{cuerpo}]");
        self.control(dlg, &format!("{nombre}Titulo"), "Text", (135, 18, 220, 32), a, None, Some(&t), None);
        self.control(dlg, &format!("{nombre}Cuerpo"), "Text", (135, 72, 220, 76), a, None, Some(&c), None);
    }
}

/// Todas las pantallas del instalador. `carpeta` es el nombre de la carpeta de instalación.
fn pantallas(carpeta: &str) -> Pantallas {
    let mut p = Pantallas::default();
    let quitar = "AX_MODO=\"Quitar\" OR REMOVE~=\"ALL\"";

    // Bienvenida (instalar o actualizar): para quién, la carpeta y el acceso del escritorio. La
    // elección va en una tarjeta dibujada en el fondo (AxFondoBienvenida) del gris con que
    // Windows pinta los botones de opción, que no pueden ser transparentes.
    let d = "AxBienvenida";
    let todos = "AX_ALCANCE=\"todos\"";
    let yo = "AX_ALCANCE<>\"todos\"";
    let carpeta_yo = format!("[LocalAppDataFolder]Programs\\{carpeta}\\");
    let carpeta_todos = format!("[%ProgramW6432]\\{carpeta}\\");
    p.dialogo(d, 370, 270, 3, "Alcance", Some("Instalar"), Some("Cancelar"));
    p.control(d, "AAFondo", "Bitmap", (0, 0, 370, 234), VISIBLE, None, Some(FONDO_BIENVENIDA), None);
    p.control(d, "Linea", "Line", (0, 234, 370, 0), VISIBLE, None, None, None);
    p.control(d, "BienvenidaTitulo", "Text", (135, 14, 220, 28), TEXTO, None, Some("{\\AxTitulo}[T_INSTALAR_TITULO]"), None);
    p.control(d, "Lema", "Text", (135, 42, 220, 14), TEXTO, None, Some("{\\AxSuave}[T_LEMA]"), None);
    p.control(d, "BienvenidaCuerpo", "Text", (135, 58, 220, 36), TEXTO, None, Some("[T_BIENVENIDA]"), None);
    let (tx, ty, ta, tl) = TARJETA;
    let dentro = ta - 16;
    p.control(d, "AlcanceTitulo", "Text", (tx + 8, ty + 5, dentro, 12), TEXTO, None, Some("{\\AxSuave}[T_ALCANCE]"), None);
    p.control(d, "Alcance", "RadioButtonGroup", (tx + 8, ty + 18, dentro, 28), BOTON, Some("AX_ALCANCE"), None, Some("Escritorio"));
    p.radio("AX_ALCANCE", 1, "usuario", (0, 0, dentro, 13), "[T_SOLO_YO]");
    p.radio("AX_ALCANCE", 2, "todos", (0, 15, dentro, 13), "[T_TODOS]");
    // Con una instalación anterior el modo ya está elegido (se actualiza en el mismo).
    p.condicion(d, "Alcance", "Disable", "AX_MSI_USUARIO OR AX_MSI_TODOS");
    let nota = (tx + 8, ty + 48, dentro, tl - 52);
    p.control(d, "NotaYo", "Text", nota, TEXTO, None, Some("{\\AxSuave}[T_SOLO_YO_NOTA]"), None);
    p.control(d, "NotaTodos", "Text", nota, TEXTO_OCULTO, None, Some("{\\AxSuave}[T_TODOS_NOTA]"), None);
    p.condicion(d, "NotaYo", "Show", yo);
    p.condicion(d, "NotaYo", "Hide", todos);
    p.condicion(d, "NotaTodos", "Show", todos);
    p.condicion(d, "NotaTodos", "Hide", yo);
    // La carpeta: la que se pasó o la de la vez anterior; si no, la del modo elegido.
    p.control(d, "CarpetaTitulo", "Text", (135, 192, 220, 11), TEXTO, None, Some("{\\AxSuave}[T_CARPETA]"), None);
    for (nombre, texto, cuando) in [
        ("CarpetaFija", "[INSTALLDIR]", "AX_CARPETA_FIJA".to_owned()),
        ("CarpetaYo", carpeta_yo.as_str(), format!("NOT AX_CARPETA_FIJA AND {yo}")),
        ("CarpetaTodos", carpeta_todos.as_str(), format!("NOT AX_CARPETA_FIJA AND {todos}")),
    ] {
        p.control(d, nombre, "Text", (135, 203, 220, 28), TEXTO_OCULTO, None, Some(texto), None);
        p.condicion(d, nombre, "Show", &cuando);
        p.condicion(d, nombre, "Hide", &format!("NOT ({cuando})"));
    }
    // Abajo a la izquierda, una sobre otra: el acceso del escritorio y actualizar sola (esta,
    // solo para tu usuario: para todos, Axolot solo avisa de las versiones nuevas).
    p.control(d, "Escritorio", "CheckBox", (15, 238, 215, 13), BOTON, Some("DESKTOP_SHORTCUT"), Some("[T_ESCRITORIO]"), Some("ActualizarSolo"));
    p.control(d, "ActualizarSolo", "CheckBox", (15, 252, 215, 13), BOTON, Some("ACTUALIZAR_SOLO"), Some("[T_ACTUALIZAR_SOLO]"), Some("Instalar"));
    p.condicion(d, "ActualizarSolo", "Show", yo);
    p.condicion(d, "ActualizarSolo", "Hide", todos);
    // Dos botones Instalar en el mismo lugar: el de «para todos» lleva el escudo de UAC.
    p.control(d, "Instalar", "PushButton", (236, 243, 60, 17), BOTON, None, Some("&[T_INSTALAR]"), Some("InstalarTodos"));
    p.control(d, "InstalarTodos", "PushButton", (236, 243, 60, 17), ACTIVO | ESCUDO, None, Some("&[T_INSTALAR]"), Some("Cancelar"));
    p.control(d, "Cancelar", "PushButton", (304, 243, 56, 17), BOTON, None, Some("[T_CANCELAR]"), Some("Alcance"));
    p.condicion(d, "Escritorio", "Hide", "SIN_ACCESOS");
    for (boton, cuando, otro, por_usuario, destino) in [
        ("Instalar", yo, todos, "1", carpeta_yo.as_str()),
        ("InstalarTodos", todos, yo, "{}", carpeta_todos.as_str()),
    ] {
        p.condicion(d, boton, "Show", cuando);
        p.condicion(d, boton, "Default", cuando);
        p.condicion(d, boton, "Hide", otro);
        // Paquete de doble propósito: ALLUSERS=2 y MSIINSTALLPERUSER=1 (usuario) o vacío (todos).
        p.evento(d, boton, "[ALLUSERS]", "2", "1", 1);
        p.evento(d, boton, "[MSIINSTALLPERUSER]", por_usuario, "1", 2);
        p.evento(d, boton, "[INSTALLDIR]", destino, "NOT AX_CARPETA_FIJA", 3);
        p.evento(d, boton, "SetTargetPath", "INSTALLDIR", "1", 4);
        p.evento(d, boton, "EndDialog", "Return", "1", 5);
    }
    p.evento(d, "Cancelar", "EndDialog", "Exit", "1", 1);

    // Ya instalado: reparar o quitar.
    let d = "AxMantenimiento";
    p.dialogo(d, 370, 270, 3, "Reparar", Some("Reparar"), Some("Cancelar"));
    p.grande(d);
    p.titulo_y_cuerpo(d, "Mant", "T_MANT_TITULO", "T_MANT_CUERPO", false);
    p.control(d, "Reparar", "PushButton", (168, 243, 60, 17), BOTON, None, Some("&[T_REPARAR]"), Some("Quitar"));
    p.control(d, "Quitar", "PushButton", (236, 243, 60, 17), BOTON, None, Some("[T_QUITAR]"), Some("Cancelar"));
    p.control(d, "Cancelar", "PushButton", (304, 243, 56, 17), BOTON, None, Some("[T_CANCELAR]"), Some("Reparar"));
    p.evento(d, "Reparar", "[AX_MODO]", "Reparar", "1", 1);
    p.evento(d, "Reparar", "Reinstall", "ALL", "1", 2);
    p.evento(d, "Reparar", "ReinstallMode", "ecmus", "1", 3);
    p.evento(d, "Reparar", "EndDialog", "Return", "1", 4);
    p.evento(d, "Quitar", "[AX_MODO]", "Quitar", "1", 1);
    p.evento(d, "Quitar", "Remove", "ALL", "1", 2);
    p.evento(d, "Quitar", "EndDialog", "Return", "1", 3);
    p.evento(d, "Cancelar", "EndDialog", "Exit", "1", 1);

    // Avance (sin botón de cerrar: solo Cancelar, que pregunta).
    let d = "AxAvance";
    p.dialogo(d, 370, 270, 1, "Cancelar", None, Some("Cancelar"));
    p.con_banner(d);
    for (nombre, texto, cuando) in [
        ("TituloInstalar", "T_INSTALANDO", "NOT Installed"),
        ("TituloReparar", "T_REPARANDO", "Installed AND NOT (AX_MODO=\"Quitar\" OR REMOVE~=\"ALL\")"),
        ("TituloQuitar", "T_QUITANDO", quitar),
    ] {
        let t = format!("{{\\AxTituloBanner}}[{texto}]");
        p.control(d, nombre, "Text", (15, 14, 300, 18), TEXTO_OCULTO, None, Some(&t), None);
        p.condicion(d, nombre, "Show", cuando);
    }
    p.control(d, "Espera", "Text", (20, 64, 330, 24), TEXTO, None, Some("[T_ESPERA]"), None);
    p.control(d, "Barra", "ProgressBar", (20, 96, 330, 12), VISIBLE, None, None, None);
    p.control(d, "Accion", "Text", (20, 114, 330, 14), TEXTO, None, None, None);
    p.control(d, "Cancelar", "PushButton", (304, 243, 56, 17), BOTON, None, Some("[T_CANCELAR]"), None);
    p.mapeos.push(vec![s(d), s("Barra"), s("SetProgress"), s("Progress")]);
    p.mapeos.push(vec![s(d), s("Accion"), s("ActionText"), s("Text")]);
    p.evento(d, "Cancelar", "SpawnDialog", "AxCancelar", "1", 1);

    // ¿Cancelar?
    let d = "AxCancelar";
    p.dialogo(d, 260, 85, 3, "No", Some("No"), Some("No"));
    p.control(d, "Pregunta", "Text", (15, 15, 230, 30), VISIBLE | ACTIVO | SIN_PREFIJO, None, Some("[T_PREGUNTA]"), None);
    p.control(d, "Si", "PushButton", (132, 57, 56, 17), BOTON, None, Some("&[T_SI]"), Some("No"));
    p.control(d, "No", "PushButton", (196, 57, 56, 17), BOTON, None, Some("&[T_NO]"), Some("Si"));
    p.evento(d, "Si", "EndDialog", "Exit", "1", 1);
    p.evento(d, "No", "EndDialog", "Return", "1", 1);

    // Archivos en uso (Axolot abierto). El nombre «FilesInUse» lo busca Windows Installer.
    let d = "FilesInUse";
    p.dialogo(d, 370, 270, 19, "Reintentar", Some("Reintentar"), Some("Salir"));
    p.con_banner(d);
    p.control(d, "Titulo", "Text", (15, 14, 300, 18), TEXTO, None, Some("{\\AxTituloBanner}[T_EN_USO]"), None);
    p.control(d, "Cuerpo", "Text", (20, 54, 330, 28), VISIBLE | ACTIVO | SIN_PREFIJO, None, Some("[T_EN_USO_CUERPO]"), None);
    p.control(d, "Lista", "ListBox", (20, 87, 330, 130), VISIBLE | ACTIVO | HUNDIDO, Some("FileInUseProcess"), None, Some("Reintentar"));
    p.control(d, "Salir", "PushButton", (168, 243, 60, 17), BOTON, None, Some("[T_SALIR]"), Some("Lista"));
    p.control(d, "Seguir", "PushButton", (236, 243, 60, 17), BOTON, None, Some("[T_SEGUIR]"), Some("Salir"));
    p.control(d, "Reintentar", "PushButton", (304, 243, 56, 17), BOTON, None, Some("&[T_REINTENTAR]"), Some("Seguir"));
    p.evento(d, "Reintentar", "EndDialog", "Retry", "1", 1);
    p.evento(d, "Seguir", "EndDialog", "Ignore", "1", 1);
    p.evento(d, "Salir", "EndDialog", "Exit", "1", 1);

    // Final: instalado (con «Abrir Axolot ahora») o quitado (con la carpeta de los datos).
    let d = "AxListo";
    p.dialogo(d, 370, 270, 3, "Terminar", Some("Terminar"), Some("Terminar"));
    p.grande(d);
    p.titulo_y_cuerpo(d, "Listo", "T_LISTO", "T_LISTO_CUERPO", false);
    p.titulo_y_cuerpo(d, "Quitado", "T_QUITADO", "T_QUITADO_CUERPO", true);
    // Los datos: en data/ junto al exe (para el usuario) o en %APPDATA%\Axolot (para todos).
    p.control(d, "Datos", "Text", (135, 150, 220, 40), TEXTO_OCULTO, None, Some("[INSTALLDIR]"), None);
    p.control(d, "DatosTodos", "Text", (135, 150, 220, 40), TEXTO_OCULTO, None, Some("[AppDataFolder]Axolot\\"), None);
    for c in ["ListoTitulo", "ListoCuerpo"] {
        p.condicion(d, c, "Hide", quitar);
    }
    for c in ["QuitadoTitulo", "QuitadoCuerpo"] {
        p.condicion(d, c, "Show", quitar);
    }
    p.condicion(d, "Datos", "Show", &format!("({quitar}) AND {POR_USUARIO}"));
    p.condicion(d, "DatosTodos", "Show", &format!("({quitar}) AND {POR_MAQUINA}"));
    p.control(d, "Abrir", "CheckBox", (15, 245, 160, 14), BOTON, Some("ABRIR_AXOLOT"), Some("[T_ABRIR_AHORA]"), Some("Terminar"));
    p.condicion(d, "Abrir", "Hide", "Installed OR AX_MODO=\"Quitar\" OR REMOVE~=\"ALL\"");
    p.control(d, "Terminar", "PushButton", (304, 243, 56, 17), BOTON, None, Some("&[T_TERMINAR]"), Some("Abrir"));
    p.evento(d, "Terminar", "DoAction", "AxAbrir", "ABRIR_AXOLOT=\"1\" AND NOT Installed AND NOT (REMOVE~=\"ALL\")", 1);
    p.evento(d, "Terminar", "EndDialog", "Return", "1", 2);

    // Errores y preguntas de Windows Installer: muestra solo los botones que hacen falta.
    let d = "AxError";
    p.dialogos.push(vec![
        s(d), i(50), i(50), i(270), i(105), i(VISIBLE | 2 | 0x10000), s("[ProductName]"),
        s("ErrorText"), nulo(), nulo(),
    ]);
    p.control(d, "ErrorText", "Text", (15, 15, 240, 60), VISIBLE | ACTIVO | SIN_PREFIJO, None, None, None);
    for (boton, texto, fin) in [
        ("A", "[T_CANCELAR]", "ErrorAbort"),
        ("C", "[T_CANCELAR]", "ErrorCancel"),
        ("I", "[T_SEGUIR]", "ErrorIgnore"),
        ("N", "[T_NO]", "ErrorNo"),
        ("O", "[T_OK]", "ErrorOk"),
        ("R", "[T_REINTENTAR]", "ErrorRetry"),
        ("Y", "[T_SI]", "ErrorYes"),
    ] {
        p.control(d, boton, "PushButton", (100, 80, 56, 17), BOTON, None, Some(texto), None);
        p.evento(d, boton, "EndDialog", fin, "1", 1);
    }

    // Cancelado y error.
    for (d, titulo, cuerpo) in [
        ("AxCancelado", "T_CANCELADO", "T_CANCELADO_CUERPO"),
        ("AxFallo", "T_FALLO", "T_FALLO_CUERPO"),
    ] {
        p.dialogo(d, 370, 270, 3, "Terminar", Some("Terminar"), Some("Terminar"));
        p.grande(d);
        p.titulo_y_cuerpo(d, "Fin", titulo, cuerpo, false);
        p.control(d, "Terminar", "PushButton", (304, 243, 56, 17), BOTON, None, Some("&[T_TERMINAR]"), None);
        p.evento(d, "Terminar", "EndDialog", "Exit", "1", 1);
    }
    p.con_derecha_a_izquierda();
    p
}

// ------------------------------------------------------------------------------------------
// Armar el .msi
// ------------------------------------------------------------------------------------------

/// ¿Sirve `v` de ProductVersion? `A.B.C` con A y B hasta 255 y C hasta 65535 (una cuarta parte
/// Windows Installer no la compara, así que no se acepta).
fn version_valida(v: &str) -> bool {
    let partes: Vec<&str> = v.split('.').collect();
    partes.len() == 3
        && partes.iter().zip([255u32, 255, 65535]).all(|(p, maximo)| {
            !p.is_empty() && p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit())
                && p.parse::<u32>().is_ok_and(|n| n <= maximo)
        })
}

/// Arma `salida` con los archivos de `carpeta` (la portable de la release).
pub fn armar(carpeta: &Path, salida: &Path, identidad: &Identidad, version: &str) -> io::Result<Resumen> {
    if !version_valida(version) {
        return Err(io::Error::other(format!(
            "{version:?} is not an MSI version (A.B.C, A and B up to 255, C up to 65535)"
        )));
    }
    // Sin la acción del idioma no se arma (saldría en el formato regional y no en el idioma de
    // Windows sin que nadie lo note).
    comprobar_accion(DLL_IDIOMA_UI)?;
    let rutas = paquete::listar(carpeta)?;
    if !rutas.iter().any(|r| r == crate::instalar::EXE) {
        return Err(io::Error::other(format!("{} has no {}", carpeta.display(), crate::instalar::EXE)));
    }
    if rutas.iter().any(|r| r.eq_ignore_ascii_case(crate::instalar::MARCA_TODOS)) {
        return Err(io::Error::other(format!(
            "{} must not have {} (the installer adds it)",
            carpeta.display(),
            crate::instalar::MARCA_TODOS
        )));
    }
    // Carpetas: la de instalación y las de adentro.
    let carpetas = carpetas_de(&rutas);
    let id_carpeta: BTreeMap<String, String> = carpetas
        .iter()
        .enumerate()
        .map(|(n, c)| {
            let id = if c.is_empty() { "INSTALLDIR".to_owned() } else { format!("AxDir{n}") };
            (c.clone(), id)
        })
        .collect();

    let mut archivos = Vec::new();
    for (n, rel) in rutas.iter().enumerate() {
        let ruta = carpeta.join(paquete::ruta_segura(rel).ok_or_else(|| io::Error::other(format!("unsafe path: {rel}")))?);
        let largo = fs::metadata(&ruta)?.len();
        if largo > i32::MAX as u64 {
            return Err(io::Error::other(format!("{rel} is too big for an MSI")));
        }
        let (dir, nombre) = rel.rsplit_once('/').unwrap_or(("", rel));
        archivos.push(Archivo {
            rel: rel.clone(),
            clave: if rel == crate::instalar::EXE { "AxolotExe".to_owned() } else { format!("AxArchivo{n}") },
            componente: format!("AxComp{}", id_carpeta[dir]),
            carpeta: id_carpeta[dir].clone(),
            nombre: nombre_msi(nombre, n + 1),
            largo,
            version: version_de(&ruta),
            contenido: None,
        });
    }
    // La marca «para todos» (solo se instala en ese modo; ver COMP_TODOS).
    let marca_todos = crate::instalar::TEXTO_MARCA_TODOS.as_bytes();
    archivos.push(Archivo {
        rel: crate::instalar::MARCA_TODOS.to_owned(),
        clave: "AxMarcaTodos".to_owned(),
        componente: COMP_TODOS.to_owned(),
        carpeta: "INSTALLDIR".to_owned(),
        nombre: nombre_msi(crate::instalar::MARCA_TODOS, rutas.len() + 1),
        largo: marca_todos.len() as u64,
        version: None,
        contenido: Some(marca_todos),
    });
    let total: u64 = archivos.iter().map(|a| a.largo).sum();
    if total > 1_500_000_000 {
        return Err(io::Error::other("the package is too big for one cabinet"));
    }

    // El cabinet (aparte, junto a la salida) y el hash del contenido para los GUID.
    let cab_tmp = salida.with_extension("cab.tmp");
    let mut hash = Sha1::new();
    hash.update(version.as_bytes());
    hash.update(identidad.codigo_actualizacion.as_bytes());
    {
        let mut cb = cab::CabinetBuilder::new();
        let carpeta_cab = cb.add_folder(cab::CompressionType::MsZip);
        for a in &archivos {
            carpeta_cab.add_file(a.clave.clone());
        }
        let mut escritor = cb.build(File::create(&cab_tmp)?)?;
        let mut n = 0;
        let mut buf = vec![0u8; 1 << 16];
        while let Some(mut w) = escritor.next_file()? {
            let a = &archivos[n];
            n += 1;
            debug_assert_eq!(w.file_name(), a.clave);
            hash.update(a.rel.as_bytes());
            if let Some(c) = a.contenido {
                hash.update(c);
                w.write_all(c)?;
                continue;
            }
            let mut f = BufReader::new(File::open(carpeta.join(&a.rel))?);
            loop {
                let leido = f.read(&mut buf)?;
                if leido == 0 {
                    break;
                }
                hash.update(&buf[..leido]);
                w.write_all(&buf[..leido])?;
            }
        }
        escritor.finish()?.sync_all()?;
    }
    let huella = hash.finalize();
    let huella: String = huella.iter().map(|b| format!("{b:02x}")).collect();
    let codigo_producto = guid(uuid_v5(&format!("producto:{huella}")));
    let codigo_paquete = uuid_v5(&format!("paquete:{huella}"));

    let resultado = (|| -> io::Result<()> {
        let _ = fs::remove_file(salida);
        let archivo = fs::OpenOptions::new().read(true).write(true).create_new(true).open(salida)?;
        let mut p = Package::create(PackageType::Installer, archivo)?;
        // UTF-8 para que quepan todas las escrituras (ver docs/IDIOMAS.md). El resumen solo
        // lleva ASCII: queda en 1252, la de siempre.
        p.set_database_codepage(CodePage::Utf8);
        {
            let r = p.summary_info_mut();
            r.set_codepage(CodePage::Windows1252);
            r.set_title("Installation Database");
            r.set_subject(format!("{} {version}", identidad.nombre));
            r.set_author("Axolot");
            r.set_keywords(&["Installer".to_owned(), "Axolot".to_owned()]);
            r.set_comments("PS5/PS4 Remote Play and capture-card viewer for Windows".to_owned());
            r.set_arch(PLATAFORMA.0);
            r.set_languages(&[LanguageId::from(1033u16)]);
            r.set_uuid(uuid::Uuid::from_bytes(codigo_paquete));
            r.set_page_count(VERSION_MINIMA);
            // 2 = comprimido. Sin el 8 («no hace falta administrador»), como pide un paquete de
            // doble propósito: Windows pide permiso solo si se instala para todos.
            r.set_word_count(2);
            r.set_doc_security(2);
            r.set_creating_application(format!("axolot-setup {}", env!("CARGO_PKG_VERSION")));
            r.set_creation_time_to_now();
            r.set_last_save_time_to_now();
        }
        crear_tablas(&mut p)?;
        let idiomas = idiomas_windows();
        llenar(&mut p, identidad, version, &codigo_producto, &carpetas, &id_carpeta, &archivos, &idiomas)?;
        // Las imágenes, el icono y el cabinet.
        let fondo = imagen_fondo().map_err(io::Error::other)?;
        let fondo_bienvenida = imagen_fondo_bienvenida().map_err(io::Error::other)?;
        let banner = imagen_banner().map_err(io::Error::other)?;
        p.write_stream(&format!("Binary.{FONDO}"))?.write_all(&fondo)?;
        p.write_stream(&format!("Binary.{FONDO_BIENVENIDA}"))?.write_all(&fondo_bienvenida)?;
        p.write_stream(&format!("Binary.{BANNER}"))?.write_all(&banner)?;
        p.write_stream(&format!("Binary.{ACCION_IDIOMA_UI}"))?.write_all(DLL_IDIOMA_UI)?;
        p.write_stream(&format!("Icon.{ICONO}"))?.write_all(marca::LOGO_ICO)?;
        {
            let mut w = p.write_stream(CABINET)?;
            io::copy(&mut File::open(&cab_tmp)?, &mut w)?;
        }
        p.flush()?;
        p.into_inner()?.sync_all()?;
        marcar_cadenas_multibyte(salida)?;
        retocar(salida)
    })();
    let _ = fs::remove_file(&cab_tmp);
    if let Err(e) = resultado {
        let _ = fs::remove_file(salida);
        return Err(e);
    }
    Ok(Resumen {
        archivos: archivos.len(),
        bytes: total,
        largo: fs::metadata(salida)?.len(),
        codigo_producto,
    })
}

fn insertar<F: Read + Write + io::Seek>(p: &mut Package<F>, tabla: &str, filas: Vec<Vec<Value>>) -> io::Result<()> {
    if filas.is_empty() {
        return Ok(());
    }
    p.insert_rows(Insert::into(tabla).rows(filas))
        .map_err(|e| io::Error::other(format!("{tabla}: {e}")))
}

/// La instalación es para todos los usuarios: antes de que Windows Installer lo decida,
/// ALLUSERS=2 con MSIINSTALLPERUSER vacío; después, ALLUSERS=1.
const POR_MAQUINA: &str = "(ALLUSERS=1 OR (ALLUSERS=2 AND NOT MSIINSTALLPERUSER))";
/// Lo contrario: solo para el usuario.
const POR_USUARIO: &str = "NOT (ALLUSERS=1 OR (ALLUSERS=2 AND NOT MSIINSTALLPERUSER))";
/// Raíces del registro. HKMU (-1) es HKCU si es para el usuario y HKLM si es para todos.
const HKMU: i32 = -1;
const HKCU: i32 = 1;
const HKLM: i32 = 2;
/// El componente de la marca «para todos» (ver [`crate::instalar::MARCA_TODOS`]).
const COMP_TODOS: &str = "AxCompTodos";

#[allow(clippy::too_many_arguments)]
fn llenar<F: Read + Write + io::Seek>(
    p: &mut Package<F>,
    identidad: &Identidad,
    version: &str,
    codigo_producto: &str,
    carpetas: &[String],
    id_carpeta: &BTreeMap<String, String>,
    archivos: &[Archivo],
    idiomas: &BTreeMap<&'static str, Vec<u16>>,
) -> io::Result<()> {
    let uc = identidad.codigo_actualizacion.as_str();

    // Propiedades. Paquete de doble propósito (Windows Installer 5): por defecto solo para el
    // usuario (ALLUSERS=2 y MSIINSTALLPERUSER=1, sin permisos); para todos, MSIINSTALLPERUSER
    // vacío (desde la pantalla o la línea de comandos) y Windows pide permiso de administrador.
    let mut props: Vec<(String, String)> = vec![
        ("ProductCode".into(), codigo_producto.into()),
        ("ProductName".into(), identidad.nombre.clone()),
        ("ProductVersion".into(), version.into()),
        ("ProductLanguage".into(), "1033".into()),
        ("Manufacturer".into(), "Axolot".into()),
        ("UpgradeCode".into(), uc.into()),
        ("ALLUSERS".into(), "2".into()),
        ("MSIINSTALLPERUSER".into(), "1".into()),
        ("ARPPRODUCTICON".into(), ICONO.into()),
        ("ARPURLINFOABOUT".into(), "https://github.com/Josue2727/Axolot".into()),
        ("ARPHELPLINK".into(), "https://github.com/Josue2727/Axolot/issues".into()),
        ("ARPNOMODIFY".into(), "1".into()),
        ("DefaultUIFont".into(), "AxNormal".into()),
        ("ErrorDialog".into(), "AxError".into()),
        ("DESKTOP_SHORTCUT".into(), "1".into()),
        ("ABRIR_AXOLOT".into(), "1".into()),
        ("AX_ALCANCE".into(), "usuario".into()),
        ("AX_IDIOMA".into(), "en".into()),
        (
            "SecureCustomProperties".into(),
            "INSTALLDIR;AX_ANTERIOR;AX_NUEVA;AX_EXE;AX_MSI_USUARIO;AX_MSI_TODOS;AX_CARPETA_PREVIA;\
             AX_CARPETA_FIJA;AX_PREVIO_ESCRITORIO;AX_DESDE_UI;DESKTOP_SHORTCUT;SIN_ACCESOS;\
             ACTUALIZAR_SOLO;AX_LANGID_UI;AX_PRODUCTO_USUARIO;AX_PRODUCTO_TODOS;\
             AX_CARPETA_USUARIO;AX_CARPETA_TODOS"
                .into(),
        ),
    ];
    // Los textos: uno por idioma (lo que le falte a un borrador, en inglés). Los que se repiten
    // ocupan un solo lugar en la base de datos. `T_…` dice cuál se muestra: el inglés hasta
    // que las acciones AxT_… lo cambian por el del idioma elegido.
    for (prop, _) in TEXTOS {
        props.push(((*prop).into(), format!("{prop}.{}", chiaki_i18n::BASE)));
    }
    for codigo in std::iter::once(chiaki_i18n::BASE).chain(idiomas.keys().copied()) {
        let otro = idioma(codigo);
        for (prop, clave) in TEXTOS {
            props.push((format!("{prop}.{}", sufijo(codigo)), otro.t(clave).into()));
        }
    }
    insertar(p, "Property", props.into_iter().map(|(a, b)| vec![s(&a), s(&b)]).collect())?;

    // Carpetas: ProgramFiles64Folder es %LOCALAPPDATA%\Programs para el usuario y
    // C:\Program Files para todos.
    let mut dirs = vec![
        vec![s("TARGETDIR"), nulo(), s("SourceDir")],
        vec![s("ProgramFiles64Folder"), s("TARGETDIR"), s(".")],
        vec![s("ProgramMenuFolder"), s("TARGETDIR"), s(".")],
        vec![s("DesktopFolder"), s("TARGETDIR"), s(".")],
    ];
    for (n, c) in carpetas.iter().enumerate() {
        let (padre, nombre) = match c.rsplit_once('/') {
            Some((pa, no)) => (id_carpeta[pa].clone(), no.to_owned()),
            None if c.is_empty() => ("ProgramFiles64Folder".to_owned(), identidad.carpeta.clone()),
            None => ("INSTALLDIR".to_owned(), c.clone()),
        };
        dirs.push(vec![s(&id_carpeta[c]), s(&padre), s(&nombre_msi(&nombre, 90_000 + n))]);
    }
    insertar(p, "Directory", dirs)?;

    // Componentes: uno por carpeta con archivos (más la marca «para todos»), el del registro y
    // los de los accesos. Su llave es un valor en HKMU, así sirve para los dos modos.
    const BITS64: i32 = 256;
    const LLAVE_REGISTRO: i32 = 4;
    let clave = identidad.clave.as_str();
    let rel_de: BTreeMap<&str, &str> = id_carpeta.iter().map(|(rel, id)| (id.as_str(), rel.as_str())).collect();
    let mut de_archivos: BTreeMap<&str, (&str, Option<&str>)> = BTreeMap::new();
    for a in archivos {
        let rel = rel_de.get(a.carpeta.as_str()).copied().unwrap_or_default();
        let condicion = if a.componente == COMP_TODOS {
            Some(POR_MAQUINA)
        } else if rel == "data" || rel.starts_with("data/") {
            // data/ es el modo portable: para todos, cada usuario tiene la suya en %APPDATA%.
            Some(POR_USUARIO)
        } else {
            None
        };
        de_archivos.entry(a.componente.as_str()).or_insert((a.carpeta.as_str(), condicion));
    }
    let mut comps = Vec::new();
    let mut feat = Vec::new();
    let mut registro = Vec::new();
    for (comp, (dir, condicion)) in &de_archivos {
        let sufijo = &comp["AxComp".len()..];
        let llave = format!("AxReg{sufijo}");
        let rel = rel_de.get(dir).copied().unwrap_or_default();
        comps.push(vec![
            s(comp),
            s(&guid(uuid_v5(&format!("componente:{uc}:{comp}:{rel}")))),
            s(dir),
            i(BITS64 | LLAVE_REGISTRO),
            opt(*condicion),
            s(&llave),
        ]);
        feat.push(vec![s("Principal"), s(comp)]);
        registro.push(vec![s(&llave), i(HKMU), s(clave), s(&format!("Archivos_{sufijo}")), s("#1"), s(comp)]);
    }
    let extra = [
        ("AxRegistro", "INSTALLDIR", None, "AxRegVersion"),
        ("AxMenu", "ProgramMenuFolder", Some("NOT SIN_ACCESOS"), "AxRegMenu"),
        ("AxEscritorio", "DesktopFolder", Some("DESKTOP_SHORTCUT AND NOT SIN_ACCESOS"), "AxRegEscritorio"),
        // «Actualizar automáticamente al abrir»: lo deja en HKCU para que Axolot lo pase a sus
        // ajustes al abrir (como el .exe, ver sistema::dejar_actualizar_solo). Sin marcar, no
        // se toca lo que ya hubiera elegido. Transitivo: Axolot borra el valor al leerlo, y así
        // «Reparar» (sin la propiedad) no lo vuelve a poner ni prende otra vez lo que se apagó.
        ("AxActualizarSolo", "INSTALLDIR", Some("ACTUALIZAR_SOLO"), "AxRegActualizarSolo"),
    ];
    const TRANSITIVO: i32 = 64;
    for (comp, dir, condicion, llave) in extra {
        let transitivo = if comp == "AxActualizarSolo" { TRANSITIVO } else { 0 };
        comps.push(vec![
            s(comp),
            s(&guid(uuid_v5(&format!("componente:{uc}:{comp}")))),
            s(dir),
            i(BITS64 | LLAVE_REGISTRO | transitivo),
            opt(condicion),
            s(llave),
        ]);
        feat.push(vec![s("Principal"), s(comp)]);
    }
    insertar(p, "Component", comps)?;
    insertar(p, "Feature", vec![vec![s("Principal"), nulo(), s("Axolot"), nulo(), i(0), i(1), s("INSTALLDIR"), i(0)]])?;
    insertar(p, "FeatureComponents", feat)?;

    // Archivos (todos en el cabinet, en orden) y el medio.
    const VITAL: i32 = 512;
    let filas = archivos
        .iter()
        .enumerate()
        .map(|(n, a)| {
            let (v, l) = match &a.version {
                Some((v, l)) => (s(v), opt(l.as_deref())),
                None => (nulo(), nulo()),
            };
            vec![s(&a.clave), s(&a.componente), s(&a.nombre), i(a.largo as i32), v, l, i(VITAL), i(n as i32 + 1)]
        })
        .collect();
    insertar(p, "File", filas)?;
    insertar(p, "Media", vec![vec![i(1), i(archivos.len() as i32), nulo(), s(&format!("#{CABINET}")), nulo(), nulo()]])?;

    // Registro (HKMU): la versión y la carpeta (para la próxima actualización, y para reparar y
    // desinstalar en la carpeta que sea), qué producto las escribió, una marca por carpeta y una
    // por acceso. «*» crea la clave al instalar y la borra al desinstalar.
    registro.extend([
        vec![s("AxRegClave"), i(HKMU), s(clave), s("*"), nulo(), s("AxRegistro")],
        vec![s("AxRegVersion"), i(HKMU), s(clave), s("Version"), s("[ProductVersion]"), s("AxRegistro")],
        vec![s("AxRegCarpeta"), i(HKMU), s(clave), s("Carpeta"), s("[INSTALLDIR]"), s("AxRegistro")],
        vec![s("AxRegProducto"), i(HKMU), s(clave), s("Producto"), s("[ProductCode]"), s("AxRegistro")],
        vec![s("AxRegMenu"), i(HKMU), s(clave), s("Menu"), s("#1"), s("AxMenu")],
        vec![s("AxRegEscritorio"), i(HKMU), s(clave), s("Escritorio"), s("#1"), s("AxEscritorio")],
        vec![
            s("AxRegActualizarSolo"),
            // HKMU como todo: con la instalación para tu usuario es HKCU, donde lo busca Axolot.
            i(HKMU),
            s(&format!(r"Software\{}", identidad.carpeta)),
            s("ActualizarAlAbrir"),
            s("#1"),
            s("AxActualizarSolo"),
        ],
    ]);
    insertar(p, "Registry", registro)?;

    // Accesos directos (no anunciados). El destino va como ruta y no como [#archivo] porque el
    // exe es de otro componente (ICE69).
    let acceso = nombre_msi(&identidad.acceso, 80_000);
    let descripcion = "PS5/PS4 Remote Play and capture-card viewer";
    let destino = format!("[INSTALLDIR]{}", crate::instalar::EXE);
    let fila_acceso = |clave_acceso: &str, dir: &str, comp: &str| {
        vec![
            s(clave_acceso), s(dir), s(&acceso), s(comp), s(&destino), nulo(), s(descripcion),
            nulo(), nulo(), nulo(), nulo(), s("INSTALLDIR"), nulo(), nulo(), nulo(), nulo(),
        ]
    };
    insertar(p, "Shortcut", vec![
        fila_acceso("AxAccesoMenu", "ProgramMenuFolder", "AxMenu"),
        fila_acceso("AxAccesoEscritorio", "DesktopFolder", "AxEscritorio"),
    ])?;

    // Al desinstalar se quitan las carpetas que queden vacías (data/ se queda si tiene algo).
    const AL_QUITAR: i32 = 2;
    let quitar = carpetas
        .iter()
        .enumerate()
        .map(|(n, c)| vec![s(&format!("AxQuitarDir{n}")), s("AxRegistro"), nulo(), s(&id_carpeta[c]), i(AL_QUITAR)])
        .collect();
    insertar(p, "RemoveFile", quitar)?;

    insertar(p, "Icon", vec![vec![s(ICONO), Value::Binary]])?;
    insertar(p, "Binary", vec![
        vec![s(FONDO), Value::Binary],
        vec![s(FONDO_BIENVENIDA), Value::Binary],
        vec![s(BANNER), Value::Binary],
        vec![s(ACCION_IDIOMA_UI), Value::Binary],
    ])?;

    // Actualizar: quita cualquier versión anterior (o la misma); detecta una más nueva.
    const MIGRAR: i32 = 1;
    const SOLO_DETECTAR: i32 = 2;
    const MAX_INCLUSIVO: i32 = 512;
    insertar(p, "Upgrade", vec![
        vec![s(uc), nulo(), s(version), nulo(), i(MIGRAR | MAX_INCLUSIVO), nulo(), s("AX_ANTERIOR")],
        vec![s(uc), s(version), nulo(), nulo(), i(SOLO_DETECTAR), nulo(), s("AX_NUEVA")],
    ])?;

    // Lo que se busca al empezar (en HKCU y en HKLM de 64 bits): el .exe instalado, este .msi
    // instalado en cada modo, y la carpeta y el acceso del escritorio de la vez anterior.
    const CRUDO_64: i32 = 2 | 16;
    let mut buscar = Vec::new();
    let mut appsearch = Vec::new();
    for (propiedad, firma, llave, valor, raices) in [
        ("AX_EXE", "AxBuscarExe", identidad.clave_exe.as_str(), "UninstallString", &[HKCU, HKLM][..]),
        ("AX_MSI_USUARIO", "AxBuscarUsuario", clave, "Version", &[HKCU][..]),
        ("AX_MSI_TODOS", "AxBuscarTodos", clave, "Version", &[HKLM][..]),
        ("AX_PREVIO_ESCRITORIO", "AxBuscarEscritorio", clave, "Escritorio", &[HKCU, HKLM][..]),
        ("AX_CARPETA_PREVIA", "AxBuscarCarpeta", clave, "Carpeta", &[HKCU, HKLM][..]),
    ] {
        for raiz in raices {
            let firma = format!("{firma}{}", if *raiz == HKLM { "Todos" } else { "" });
            buscar.push(vec![s(&firma), i(*raiz), s(llave), s(valor), i(CRUDO_64)]);
            appsearch.push(vec![s(propiedad), s(&firma)]);
        }
    }
    // Para reparar y desinstalar: la carpeta de cada modo por separado, con el producto que la
    // escribió (la de HKCU y la de HKLM pueden ser de dos versiones instaladas a la vez).
    buscar.push(vec![s("AxBuscarProducto"), i(HKCU), s(clave), s("Producto"), i(CRUDO_64)]);
    buscar.push(vec![s("AxBuscarProductoTodos"), i(HKLM), s(clave), s("Producto"), i(CRUDO_64)]);
    for (propiedad, firma) in [
        ("AX_PRODUCTO_USUARIO", "AxBuscarProducto"),
        ("AX_PRODUCTO_TODOS", "AxBuscarProductoTodos"),
        ("AX_CARPETA_USUARIO", "AxBuscarCarpeta"),
        ("AX_CARPETA_TODOS", "AxBuscarCarpetaTodos"),
    ] {
        appsearch.push(vec![s(propiedad), s(firma)]);
    }
    insertar(p, "RegLocator", buscar)?;
    insertar(p, "AppSearch", appsearch)?;
    // Una actualización va en el mismo modo que la instalación anterior (Windows Installer no
    // actualiza de un modo al otro y quedarían dos). Si están las dos, vale cualquiera.
    let ya_usuario = format!("Installed OR NOT AX_MSI_USUARIO OR AX_MSI_TODOS OR {POR_USUARIO}");
    let ya_todos = format!("Installed OR NOT AX_MSI_TODOS OR AX_MSI_USUARIO OR {POR_MAQUINA}");
    insertar(p, "LaunchCondition", vec![
        vec![s("Installed OR NOT AX_EXE"), s(&localizar("[T_EXE]"))],
        vec![s("Installed OR NOT AX_NUEVA"), s(&localizar("[T_NUEVA]"))],
        vec![s("Installed OR VersionNT >= 603"), s(&localizar("[T_WINDOWS]"))],
        vec![s(&ya_usuario), s(&localizar("[T_YA_USUARIO]"))],
        vec![s(&ya_todos), s(&localizar("[T_YA_TODOS]"))],
    ])?;

    // Acciones propias: idioma, lo de la vez anterior, ARP y abrir Axolot.
    const PONER_PROPIEDAD: i32 = 51;
    const EXE_INSTALADO_SIN_ESPERAR: i32 = 18 | 64 | 128;
    let mut acciones = Vec::new();
    let mut tempranas = Vec::new();
    // El idioma de la interfaz de Windows (no el formato regional): lo pone la DLL. Si no pudo,
    // o no cargó, AxIdiomaRegional pone UserLanguageID, como antes. Las dos, solo si no vino en
    // la línea de comandos. Con la interfaz corren en las dos secuencias (sin ella, solo en la
    // de ejecución) y la segunda vez ya está puesta.
    const DLL_DE_BINARY: i32 = 1;
    const SEGUIR_SI_FALLA: i32 = 64;
    let sin_idioma = format!("NOT {LANGID_UI}");
    acciones.push(vec![
        s(ACCION_IDIOMA_UI),
        i(DLL_DE_BINARY | SEGUIR_SI_FALLA),
        s(ACCION_IDIOMA_UI),
        s(ACCION_IDIOMA_UI),
        nulo(),
    ]);
    tempranas.push((ACCION_IDIOMA_UI.to_owned(), sin_idioma.clone()));
    acciones.push(vec![s("AxIdiomaRegional"), i(PONER_PROPIEDAD), s(LANGID_UI), s("[UserLanguageID]"), nulo()]);
    tempranas.push(("AxIdiomaRegional".to_owned(), sin_idioma));
    for (codigo, langids) in idiomas {
        let suf = sufijo(codigo);
        for (n, cond) in condiciones_idioma(langids).into_iter().enumerate() {
            let nombre = format!("AxIdioma{suf}{n}");
            acciones.push(vec![s(&nombre), i(PONER_PROPIEDAD), s("AX_IDIOMA"), s(&suf), nulo()]);
            tempranas.push((nombre, cond));
        }
    }
    // Ya con el idioma: si va de derecha a izquierda, las pantallas muestran los controles
    // gemelos (ver Pantallas::con_derecha_a_izquierda).
    let rtl: Vec<String> = idiomas
        .keys()
        .filter(|c| chiaki_i18n::es_rtl(c))
        .map(|c| format!("AX_IDIOMA=\"{}\"", sufijo(c)))
        .collect();
    if !rtl.is_empty() {
        let cond = rtl.join(" OR ");
        if cond.len() > 255 {
            return Err(io::Error::other("too many right-to-left languages for one condition"));
        }
        acciones.push(vec![s("AxDerechaAIzquierda"), i(PONER_PROPIEDAD), s(RTL), s("1"), nulo()]);
        tempranas.push(("AxDerechaAIzquierda".to_owned(), cond));
    }
    // Y cada texto apunta al suyo (T_LEMA = «T_LEMA.ja»).
    for (prop, _) in TEXTOS {
        let nombre = format!("Ax{prop}");
        acciones.push(vec![s(&nombre), i(PONER_PROPIEDAD), s(prop), s(&format!("{prop}.[AX_IDIOMA]")), nulo()]);
        tempranas.push((nombre, "1".to_owned()));
    }
    for (nombre, propiedad, valor) in [
        ("AxCarpetaFija", "AX_CARPETA_FIJA", Some("1")),
        ("AxCarpetaPrevia", "INSTALLDIR", Some("[AX_CARPETA_PREVIA]")),
        ("AxCarpetaUsuario", "INSTALLDIR", Some("[AX_CARPETA_USUARIO]")),
        ("AxCarpetaTodos", "INSTALLDIR", Some("[AX_CARPETA_TODOS]")),
        ("AxPorMaquina", "MSIINSTALLPERUSER", None),
        ("AxAlcanceTodos", "AX_ALCANCE", Some("todos")),
        ("AxSinEscritorio", "DESKTOP_SHORTCUT", None),
        ("AxEscritorioCero", "DESKTOP_SHORTCUT", None),
        ("AxAccesosCero", "SIN_ACCESOS", None),
        ("AxActualizarCero", "ACTUALIZAR_SOLO", None),
        ("AxDesdeUI", "AX_DESDE_UI", Some("1")),
        ("AxUbicacion", "ARPINSTALLLOCATION", Some("[INSTALLDIR]")),
    ] {
        acciones.push(vec![s(nombre), i(PONER_PROPIEDAD), s(propiedad), opt(valor), nulo()]);
    }
    acciones.push(vec![s("AxAbrir"), i(EXE_INSTALADO_SIN_ESPERAR), s("AxolotExe"), nulo(), nulo()]);
    insertar(p, "CustomAction", acciones)?;

    // Las secuencias. AppSearch va antes de FindRelatedProducts para que, con la interfaz, el
    // modo ya sea el de la instalación anterior cuando se buscan los productos relacionados.
    // - Una actualización va a la carpeta de la vez anterior (salvo que se pase INSTALLDIR) y en
    //   el mismo modo: con la interfaz se elige solo (AxPorMaquina); sin ella hay que pasarlo
    //   (MSIINSTALLPERUSER="" o ALLUSERS=1) y si no, LaunchConditions lo explica.
    // - Si la vez anterior no hubo acceso en el escritorio, la casilla empieza sin marcar; lo que
    //   se elija en la pantalla vale (AX_DESDE_UI) y la ejecución no lo pisa.
    // - Reparar y desinstalar van a la carpeta donde quedó este producto (sin esto, Windows
    //   Installer vuelve a la de fábrica y deja los archivos de otra carpeta): la del modo cuyo
    //   «Producto» es este, porque puede haber otra versión instalada en el otro modo.
    let anterior = "(AX_MSI_USUARIO OR AX_MSI_TODOS)";
    // Las que eligen el idioma van de 1 en adelante y lo demás, detrás (AppSearch en 400 o más
    // allá si hay muchos idiomas): lo que cuenta es el orden, no el número.
    let base = (tempranas.len() as i32 + 3).max(400);
    if base + 20 >= 700 {
        return Err(io::Error::other("too many language actions"));
    }
    // En las condiciones, una propiedad con «0» vale como verdadera: DESKTOP_SHORTCUT=0 o
    // SIN_ACCESOS=0 en la línea de comandos se vacían para que digan lo que parecen.
    let previas = [
        ("AxEscritorioCero", "DESKTOP_SHORTCUT=\"0\"".to_owned(), base - 2),
        ("AxAccesosCero", "SIN_ACCESOS=\"0\"".to_owned(), base - 1),
        ("AxCarpetaFija", "NOT Installed AND (INSTALLDIR OR AX_CARPETA_PREVIA)".to_owned(), base + 1),
        ("AxCarpetaPrevia", "NOT Installed AND NOT INSTALLDIR AND AX_CARPETA_PREVIA".to_owned(), base + 2),
        ("AxActualizarCero", "ACTUALIZAR_SOLO=\"0\"".to_owned(), base + 7),
        (
            "AxCarpetaUsuario",
            "Installed AND NOT INSTALLDIR AND AX_PRODUCTO_USUARIO = ProductCode AND AX_CARPETA_USUARIO".to_owned(),
            base + 8,
        ),
        (
            "AxCarpetaTodos",
            "Installed AND NOT INSTALLDIR AND AX_PRODUCTO_TODOS = ProductCode AND AX_CARPETA_TODOS".to_owned(),
            base + 9,
        ),
        (
            "AxSinEscritorio",
            format!("{anterior} AND NOT AX_PREVIO_ESCRITORIO AND NOT Installed AND NOT AX_DESDE_UI"),
            base + 3,
        ),
    ];
    let solo_interfaz = [
        ("AxPorMaquina", "NOT Installed AND AX_MSI_TODOS AND NOT AX_MSI_USUARIO".to_owned(), base + 4),
        ("AxAlcanceTodos", format!("NOT Installed AND {POR_MAQUINA}"), base + 5),
        ("AxDesdeUI", "1".to_owned(), base + 6),
    ];
    let comunes: Vec<(String, Option<String>, i32)> = tempranas
        .iter()
        .enumerate()
        .map(|(n, (a, c))| (a.clone(), Some(c.clone()), n as i32 + 1))
        .chain([("AppSearch".to_owned(), None, base)])
        .chain(previas.iter().map(|(a, c, n)| ((*a).to_owned(), Some(c.clone()), *n)))
        .chain([
            ("FindRelatedProducts".to_owned(), None, base + 10),
            ("LaunchConditions".to_owned(), None, base + 20),
            ("ValidateProductID".to_owned(), None, 700),
            ("CostInitialize".to_owned(), None, 800),
            ("FileCost".to_owned(), None, 900),
            ("CostFinalize".to_owned(), None, 1000),
            ("MigrateFeatureStates".to_owned(), None, 1200),
        ])
        .collect();
    let mut ejecutar = comunes.clone();
    ejecutar.extend([
        ("AxUbicacion".to_owned(), None, 1001),
        ("InstallValidate".to_owned(), None, 1400),
        ("RemoveExistingProducts".to_owned(), None, 1401),
        ("InstallInitialize".to_owned(), None, 1500),
        ("ProcessComponents".to_owned(), None, 1600),
        ("UnpublishFeatures".to_owned(), None, 1800),
        ("RemoveRegistryValues".to_owned(), None, 2600),
        ("RemoveShortcuts".to_owned(), None, 3200),
        ("RemoveFiles".to_owned(), None, 3500),
        ("InstallFiles".to_owned(), None, 4000),
        ("CreateShortcuts".to_owned(), None, 4500),
        ("WriteRegistryValues".to_owned(), None, 5000),
        ("RegisterUser".to_owned(), None, 6000),
        ("RegisterProduct".to_owned(), None, 6100),
        ("PublishFeatures".to_owned(), None, 6300),
        ("PublishProduct".to_owned(), None, 6400),
        ("InstallFinalize".to_owned(), None, 6600),
    ]);
    let finales = [
        ("AxListo".to_owned(), None, -1),
        ("AxCancelado".to_owned(), None, -2),
        ("AxFallo".to_owned(), None, -3),
    ];
    let mut ui = comunes;
    ui.extend(solo_interfaz.iter().map(|(a, c, n)| ((*a).to_owned(), Some(c.clone()), *n)));
    ui.extend([
        ("AxBienvenida".to_owned(), Some("NOT Installed".to_owned()), 1297),
        ("AxMantenimiento".to_owned(), Some("Installed AND NOT RESUME AND NOT Preselected".to_owned()), 1298),
        ("AxAvance".to_owned(), None, 1299),
        ("ExecuteAction".to_owned(), None, 1300),
    ]);
    ui.extend(finales.clone());
    let filas = |v: Vec<(String, Option<String>, i32)>| {
        v.into_iter()
            .map(|(a, c, n)| vec![s(&a), opt(c.as_deref()), i(n)])
            .collect::<Vec<_>>()
    };
    insertar(p, "InstallExecuteSequence", filas(ejecutar))?;
    insertar(p, "InstallUISequence", filas(ui))?;
    let admin = |extra: Vec<(&str, i32)>| {
        [("CostInitialize", 800), ("FileCost", 900), ("CostFinalize", 1000)]
            .into_iter()
            .chain(extra)
            .map(|(a, n)| vec![s(a), nulo(), i(n)])
            .collect::<Vec<_>>()
    };
    insertar(p, "AdminExecuteSequence", admin(vec![
        ("InstallValidate", 1400),
        ("InstallInitialize", 1500),
        ("InstallAdminPackage", 3900),
        ("InstallFiles", 4000),
        ("InstallFinalize", 6600),
    ]))?;
    // La instalación administrativa (msiexec /a) también necesita sus pantallas finales (ICE20).
    let mut admin_ui = admin(vec![("ExecuteAction", 1300)]);
    admin_ui.extend(filas(finales.to_vec()));
    insertar(p, "AdminUISequence", admin_ui)?;

    // Letras de las pantallas: Segoe UI; los títulos en el morado de la marca.
    const BLANCO: i32 = 0xFFFFFF;
    let morado = 0x40 * 65536 + 0x12 * 256 + 0x1A;
    let suave = 0x70 * 65536 + 0x52 * 256 + 0x5B;
    const NEGRITA: i32 = 1;
    insertar(p, "TextStyle", vec![
        vec![s("AxNormal"), s("Segoe UI"), i(9), nulo(), i(0)],
        vec![s("AxTitulo"), s("Segoe UI"), i(14), i(morado), i(NEGRITA)],
        vec![s("AxSuave"), s("Segoe UI"), i(9), i(suave), i(0)],
        vec![s("AxTituloBanner"), s("Segoe UI"), i(12), i(BLANCO), i(NEGRITA)],
    ])?;
    insertar(p, "CheckBox", vec![
        vec![s("DESKTOP_SHORTCUT"), s("1")],
        vec![s("ABRIR_AXOLOT"), s("1")],
        vec![s("ACTUALIZAR_SOLO"), s("1")],
    ])?;

    let pan = pantallas(&identidad.carpeta);
    insertar(p, "Dialog", pan.dialogos)?;
    insertar(p, "Control", pan.controles)?;
    insertar(p, "ControlEvent", pan.eventos)?;
    insertar(p, "ControlCondition", pan.condiciones)?;
    insertar(p, "EventMapping", pan.mapeos)?;
    insertar(p, "RadioButton", pan.radios)?;
    Ok(())
}

/// Bit del contador de referencias de `_StringPool` con el que `msi.dll` marca las cadenas que
/// no son ASCII. Sin él, en una base UTF-8 Windows toma un carácter por byte y deja ceros de
/// relleno al final («Installing Axolot…» se lee con dos ceros detrás; un texto en japonés, con
/// casi el doble). El crate `msi` no lo pone. No está documentado: es lo que escribe `msi.dll`
/// al guardar una cadena así, y con él lee bien la del crate (ver docs/IDIOMAS.md).
const CADENA_MULTIBYTE: u16 = 0x8000;

/// El nombre del flujo de una tabla dentro del `.msi` (la codificación de Windows Installer,
/// igual que el crate `msi`): dos letras por carácter desde U+3800, detrás de U+4840.
fn flujo_de_tabla(tabla: &str) -> String {
    let b64 = |c: char| match c {
        '0'..='9' => Some(c as u32 - '0' as u32),
        'A'..='Z' => Some(10 + c as u32 - 'A' as u32),
        'a'..='z' => Some(36 + c as u32 - 'a' as u32),
        '.' => Some(62),
        '_' => Some(63),
        _ => None,
    };
    let mut o = String::from('\u{4840}');
    let mut letras = tabla.chars().peekable();
    while let Some(c) = letras.next() {
        let Some(v) = b64(c) else {
            o.push(c);
            continue;
        };
        match letras.peek().copied().and_then(b64) {
            Some(v2) => {
                letras.next();
                o.extend(char::from_u32(0x3800 + (v2 << 6) + v));
            }
            None => o.extend(char::from_u32(0x4800 + v)),
        }
    }
    o
}

/// Pone [`CADENA_MULTIBYTE`] en las cadenas que no son ASCII del `.msi`, como `msi.dll` al
/// guardar una base UTF-8. Va antes de [`retocar`]: si `msi.dll` abre la base sin la marca, se
/// queda con los ceros de relleno y los guarda. Devuelve cuántas marcó.
fn marcar_cadenas_multibyte(ruta: &Path) -> io::Result<usize> {
    use std::io::{Seek, SeekFrom};
    let mut cf = cfb::open_rw(ruta)?;
    let (pool, datos) = (format!("/{}", flujo_de_tabla("_StringPool")), format!("/{}", flujo_de_tabla("_StringData")));
    let mut tabla = Vec::new();
    cf.open_stream(&pool)?.read_to_end(&mut tabla)?;
    let mut cadenas = Vec::new();
    cf.open_stream(&datos)?.read_to_end(&mut cadenas)?;
    let marcadas = marcar_pool(&mut tabla, &cadenas)?;
    let mut flujo = cf.open_stream(&pool)?;
    flujo.seek(SeekFrom::Start(0))?;
    flujo.write_all(&tabla)?;
    flujo.flush()?;
    drop(flujo);
    cf.flush()?;
    Ok(marcadas)
}

/// [`marcar_cadenas_multibyte`] sobre los bytes de `_StringPool` (el código de página y, por
/// cadena, largo y referencias; las largas, con el largo en 32 bits detrás, como las escribe el
/// crate `msi`) y `_StringData` (las cadenas seguidas).
fn marcar_pool(pool: &mut [u8], datos: &[u8]) -> io::Result<usize> {
    let malo = || io::Error::new(io::ErrorKind::InvalidData, "malformed _StringPool");
    let u16_en = |b: &[u8], i: usize| b.get(i..i + 2).map(|x| u16::from_le_bytes([x[0], x[1]])).ok_or_else(malo);
    if pool.len() < 4 {
        return Err(malo());
    }
    let (mut i, mut desde, mut marcadas) = (4, 0usize, 0);
    while i < pool.len() {
        let (corto, refs) = (u16_en(pool, i)?, u16_en(pool, i + 2)?);
        let en = i + 2;
        i += 4;
        let largo = if corto == 0 && refs > 0 {
            let l = pool.get(i..i + 4).ok_or_else(malo)?;
            i += 4;
            u32::from_le_bytes([l[0], l[1], l[2], l[3]]) as usize
        } else {
            usize::from(corto)
        };
        let cadena = datos.get(desde..desde + largo).ok_or_else(malo)?;
        desde += largo;
        if !cadena.is_ascii() {
            if refs & CADENA_MULTIBYTE != 0 {
                return Err(io::Error::other("a string is referenced too many times to be marked"));
            }
            pool[en..en + 2].copy_from_slice(&(refs | CADENA_MULTIBYTE).to_le_bytes());
            marcadas += 1;
        }
    }
    if desde != datos.len() {
        return Err(malo());
    }
    Ok(marcadas)
}

/// Lo que el crate `msi` no deja escribir como lo quiere Windows, con `msi.dll`: en
/// `_Validation`, la categoría de los GUID va como «Guid» (así la escribe Microsoft y la pide
/// ICE03; el crate pone «GUID»).
fn retocar(ruta: &Path) -> io::Result<()> {
    use windows::Win32::System::ApplicationInstallationAndServicing::{
        MSIHANDLE, MsiCloseHandle, MsiDatabaseCommit, MsiDatabaseOpenViewW, MsiOpenDatabaseW, MsiViewExecute,
    };
    use windows::core::{HSTRING, PCWSTR};
    let ok = |r: u32, que: &str| {
        if r == 0 { Ok(()) } else { Err(io::Error::other(format!("{que}: Windows Installer error {r}"))) }
    };
    // SAFETY: los handles se cierran todos antes de salir; las cadenas viven durante cada llamada.
    unsafe {
        let mut db = MSIHANDLE::default();
        // MSIDBOPEN_TRANSACT = 1.
        ok(MsiOpenDatabaseW(&HSTRING::from(ruta.as_os_str()), PCWSTR(1 as _), &mut db), "MsiOpenDatabase")?;
        let r = (|| {
            let mut vista = MSIHANDLE::default();
            let sql = HSTRING::from("UPDATE `_Validation` SET `Category` = 'Guid' WHERE `Category` = 'GUID'");
            ok(MsiDatabaseOpenViewW(db, &sql, &mut vista), "MsiDatabaseOpenView")?;
            let r = ok(MsiViewExecute(vista, MSIHANDLE::default()), "MsiViewExecute");
            MsiCloseHandle(vista);
            r?;
            ok(MsiDatabaseCommit(db), "MsiDatabaseCommit")
        })();
        MsiCloseHandle(db);
        r
    }
}

/// El exe de Axolot dentro de un `.msi` ya armado (para las pruebas): lee el cabinet y saca
/// cada archivo a `destino` con su ruta. Devuelve las rutas sacadas.
#[cfg(test)]
pub fn extraer(ruta_msi: &Path, destino: &Path) -> io::Result<Vec<PathBuf>> {
    let mut p = msi::open(ruta_msi)?;
    // Clave del archivo → ruta relativa, con la tabla File y la de carpetas.
    let mut carpetas: BTreeMap<String, (Option<String>, String)> = BTreeMap::new();
    for fila in p.select_rows(msi::Select::table("Directory"))? {
        let dir = fila[0].as_str().unwrap_or_default().to_owned();
        let padre = fila[1].as_str().map(str::to_owned);
        let nombre = fila[2].as_str().unwrap_or_default();
        let largo = nombre.rsplit('|').next().unwrap_or(nombre).to_owned();
        carpetas.insert(dir, (padre, largo));
    }
    let ruta_de = |dir: &str| -> PathBuf {
        let mut partes = Vec::new();
        let mut actual = dir.to_owned();
        while actual != "INSTALLDIR" {
            let Some((padre, nombre)) = carpetas.get(&actual) else { break };
            partes.push(nombre.clone());
            match padre {
                Some(p) => actual = p.clone(),
                None => break,
            }
        }
        partes.iter().rev().collect()
    };
    let mut componentes = BTreeMap::new();
    for fila in p.select_rows(msi::Select::table("Component"))? {
        componentes.insert(
            fila[0].as_str().unwrap_or_default().to_owned(),
            fila[2].as_str().unwrap_or_default().to_owned(),
        );
    }
    let mut destinos = BTreeMap::new();
    for fila in p.select_rows(msi::Select::table("File"))? {
        let clave = fila[0].as_str().unwrap_or_default().to_owned();
        let comp = fila[1].as_str().unwrap_or_default();
        let nombre = fila[2].as_str().unwrap_or_default();
        let largo = nombre.rsplit('|').next().unwrap_or(nombre);
        let dir = componentes.get(comp).cloned().unwrap_or_default();
        destinos.insert(clave, ruta_de(&dir).join(largo));
    }
    let mut cab_bytes = Vec::new();
    p.read_stream(CABINET)?.read_to_end(&mut cab_bytes)?;
    let mut cabinet = cab::Cabinet::new(io::Cursor::new(cab_bytes))?;
    let nombres: Vec<String> = cabinet
        .folder_entries()
        .flat_map(|f| f.file_entries().map(|e| e.name().to_owned()).collect::<Vec<_>>())
        .collect();
    let mut sacadas = Vec::new();
    for n in nombres {
        let rel = destinos
            .get(&n)
            .ok_or_else(|| io::Error::other(format!("cabinet file {n} is not in the File table")))?;
        let ruta = destino.join(rel);
        if let Some(d) = ruta.parent() {
            fs::create_dir_all(d)?;
        }
        io::copy(&mut cabinet.read_file(&n)?, &mut File::create(&ruta)?)?;
        sacadas.push(rel.clone());
    }
    Ok(sacadas)
}

#[cfg(test)]
mod tests;
