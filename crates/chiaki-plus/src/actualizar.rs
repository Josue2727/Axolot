// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Versiones nuevas de Axolot: buscar la última en GitHub Releases, bajar el instalador,
//! comprobar su huella y ponerlo.
//!
//! - **Buscar** ([`buscar`]): un pedido a la API de GitHub (`releases/latest`, que no incluye
//!   borradores ni versiones de prueba). Si el repositorio no es público todavía o no tiene
//!   versiones, la API dice 404 y no hay nada que mostrar.
//! - **Bajar** ([`descargar`]): solo un instalador `axolot-setup-*.exe` publicado en
//!   `github.com/Josue2727/Axolot/releases/download/`, por HTTPS. Mientras baja se calcula su
//!   SHA-256 y se compara con la huella que publica GitHub para ese archivo (o, si no la
//!   tiene, con la de `SHA256SUMS.txt` de la misma versión). Sin huella, o con otra, no se usa.
//! - **Poner** ([`instalar_en_silencio`]): con la instalación para tu usuario, el instalador
//!   corre en silencio y deja la versión nueva en la misma carpeta (con Axolot abierto
//!   también: hay que reiniciarlo). La instalación para todos pide permiso de administrador:
//!   ahí se abre el instalador con su ventana ([`abrir_instalador`]). Una copia portátil (el
//!   zip) no se toca: se abre la página de la versión.
//! - **La actualización liviana** (extra (plus), [`a_probar`]): después de la 1.1, cada versión
//!   trae además `axolot-actualizacion-*.exe`, el mismo instalador sin FFmpeg ni SDL3 (casi todo
//!   lo que pesa, y no cambian de una versión a otra). Lleva la SHA-256 de cada uno: si los que
//!   ya están instalados coinciden, los deja; si falta uno o no coincide, sale con
//!   [`LIGERO_NO_SIRVE`] sin tocar nada y se baja el instalador completo. El nombre no empieza
//!   con `axolot-setup`, así la 1.0 y la 1.1 (que buscan ese nombre) siguen bajando el completo.

use std::cmp::Ordering;
use std::fmt;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

/// El repositorio de las versiones.
pub const REPO: &str = "Josue2727/Axolot";
const API_ULTIMA: &str = "https://api.github.com/repos/Josue2727/Axolot/releases/latest";
/// Lo único que se baja: archivos de las versiones de este repositorio.
const DESCARGAS: &str = "https://github.com/Josue2727/Axolot/releases/download/";
/// La página de una versión.
const PAGINAS: &str = "https://github.com/Josue2727/Axolot/releases/";

/// The installers for this machine. Windows on Arm ones have names of their own, so an x64
/// updater (1.0 takes any `axolot-setup*.exe`) never picks them.
#[cfg(not(all(windows, target_arch = "aarch64")))]
const PREFIJO_INSTALADOR: &str = "axolot-setup";
#[cfg(not(all(windows, target_arch = "aarch64")))]
const PREFIJO_LIGERO: &str = "axolot-actualizacion";
#[cfg(all(windows, target_arch = "aarch64"))]
const PREFIJO_INSTALADOR: &str = "axolot-arm64-setup";
#[cfg(all(windows, target_arch = "aarch64"))]
const PREFIJO_LIGERO: &str = "axolot-arm64-actualizacion";
/// Más grande que esto no es un instalador de Axolot.
const TAM_MAXIMO: u64 = 1 << 30;
const ESPERA_API: Duration = Duration::from_secs(15);

/// La versión que corre.
pub fn version_actual() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Una versión más nueva que la que corre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nueva {
    /// Sin la `v` del tag: `1.2.0`.
    pub version: String,
    /// La página de la versión en GitHub.
    pub pagina: String,
    /// El instalador `.exe`, si la versión lo trae.
    pub instalador: Option<Instalador>,
    /// Extra (plus): la actualización liviana (`axolot-actualizacion-*.exe`), si la trae.
    pub ligero: Option<Instalador>,
}

/// Extra (plus): el código con el que sale la actualización liviana cuando no le sirve esta
/// instalación (falta FFmpeg o SDL3, o no son los mismos): no tocó nada y hay que usar el
/// instalador completo. El mismo número que `axolot-setup` (`main.rs`, `LIGERO_NO_SIRVE`).
pub const LIGERO_NO_SIRVE: i32 = 4;

/// El instalador de una versión.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instalador {
    pub nombre: String,
    pub url: String,
    pub tam: u64,
    /// La huella que publica GitHub para el archivo (`digest`), si está.
    pub sha256: Option<[u8; 32]>,
    /// `SHA256SUMS.txt` de la misma versión, para cuando no hay `digest`.
    pub sumas: Option<String>,
}

#[derive(Debug)]
pub enum Error {
    Red(String),
    Formato(String),
    /// No hay con qué comprobar el archivo, o no coincide.
    Huella(String),
    Io(std::io::Error),
    /// El instalador terminó con este código.
    Instalador(i32),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Red(e) => write!(f, "network: {e}"),
            Error::Formato(e) => write!(f, "unexpected answer: {e}"),
            Error::Huella(e) => write!(f, "checksum: {e}"),
            Error::Io(e) => write!(f, "{e}"),
            Error::Instalador(c) => write!(f, "the installer exited with code {c}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

fn agente() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .user_agent(&format!("Axolot/{}", version_actual()))
        .https_only(true)
        .build()
}

/// `1.2.0`, `v1.2.0`, `1.2.0-beta.1` → los números y si es de prueba. `None` si no es una
/// versión.
fn partes(v: &str) -> Option<(Vec<u64>, bool)> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let v = v.split('+').next()?;
    let (numeros, prueba) = match v.split_once('-') {
        Some((n, _)) => (n, true),
        None => (v, false),
    };
    let n: Option<Vec<u64>> = numeros.split('.').map(|p| p.parse().ok()).collect();
    let n = n?;
    (!n.is_empty() && n.len() <= 4).then_some((n, prueba))
}

/// Compara dos versiones (`1.10.0` > `1.9.3`; `1.2.0` > `1.2.0-beta`).
pub fn comparar(a: &str, b: &str) -> Option<Ordering> {
    let (mut na, pa) = partes(a)?;
    let (mut nb, pb) = partes(b)?;
    let largo = na.len().max(nb.len());
    na.resize(largo, 0);
    nb.resize(largo, 0);
    Some(na.cmp(&nb).then(pb.cmp(&pa)))
}

fn hex32(s: &str) -> Option<[u8; 32]> {
    let s = s.trim();
    if s.len() != 64 || !s.is_ascii() {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// La respuesta de `releases/latest` → la versión, si es más nueva que `actual`.
pub fn interpretar(json: &str, actual: &str) -> Result<Option<Nueva>, Error> {
    let v: serde_json::Value =
        serde_json::from_str(json).map_err(|e| Error::Formato(e.to_string()))?;
    if v["draft"].as_bool().unwrap_or(false) || v["prerelease"].as_bool().unwrap_or(false) {
        return Ok(None);
    }
    let tag = v["tag_name"]
        .as_str()
        .ok_or_else(|| Error::Formato("no tag_name".into()))?;
    let version = tag.trim().trim_start_matches(['v', 'V']).to_owned();
    match comparar(&version, actual) {
        Some(Ordering::Greater) => {}
        Some(_) => return Ok(None),
        None => return Err(Error::Formato(format!("tag {tag:?} is not a version"))),
    }
    let pagina = v["html_url"]
        .as_str()
        .filter(|u| u.starts_with(PAGINAS))
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{PAGINAS}tag/{tag}"));

    let activos = v["assets"].as_array().cloned().unwrap_or_default();
    let url_de = |a: &serde_json::Value| {
        a["browser_download_url"]
            .as_str()
            .filter(|u| u.starts_with(DESCARGAS))
            .map(str::to_owned)
    };
    let sumas = activos
        .iter()
        .find(|a| a["name"].as_str() == Some("SHA256SUMS.txt"))
        .and_then(url_de);
    // El `.exe` cuyo nombre empieza con `prefijo`.
    let exe_con = |prefijo: &str| {
        activos
            .iter()
            .filter(|a| {
                a["name"].as_str().is_some_and(|n| {
                    let n = n.to_ascii_lowercase();
                    n.starts_with(prefijo) && n.ends_with(".exe")
                })
            })
            // Si hubiera más de uno, el que lleva la versión en el nombre.
            .max_by_key(|a| a["name"].as_str().is_some_and(|n| n.contains(&version)))
            .and_then(|a| {
                Some(Instalador {
                    nombre: a["name"].as_str()?.to_owned(),
                    url: url_de(a)?,
                    tam: a["size"].as_u64().unwrap_or(0),
                    sha256: a["digest"]
                        .as_str()
                        .and_then(|d| d.strip_prefix("sha256:"))
                        .and_then(hex32),
                    sumas: sumas.clone(),
                })
            })
            // Un nombre con `/` o `\` no es un archivo de la versión.
            .filter(|i| !i.nombre.contains(['/', '\\']) && i.nombre != ".." && i.nombre != ".")
    };
    let instalador = exe_con(PREFIJO_INSTALADOR);
    let ligero = exe_con(PREFIJO_LIGERO);
    Ok(Some(Nueva {
        version,
        pagina,
        instalador,
        ligero,
    }))
}

/// Busca una versión más nueva. `Ok(None)`: no hay (o el repositorio todavía no es público).
/// Bloquea (un pedido HTTP): llamar en un hilo de fondo.
pub fn buscar() -> Result<Option<Nueva>, Error> {
    let r = agente()
        .get(API_ULTIMA)
        .timeout(ESPERA_API)
        .set("Accept", "application/vnd.github+json")
        .set("X-GitHub-Api-Version", "2022-11-28")
        .call();
    match r {
        Ok(resp) => {
            let texto = resp.into_string().map_err(|e| Error::Red(e.to_string()))?;
            interpretar(&texto, version_actual())
        }
        // Repositorio privado o sin versiones publicadas.
        Err(ureq::Error::Status(404, _)) => Ok(None),
        Err(ureq::Error::Status(c, _)) => Err(Error::Red(format!("HTTP {c}"))),
        Err(e) => Err(Error::Red(e.to_string())),
    }
}

/// La huella de `nombre` en un `SHA256SUMS.txt` (`<hex>  <nombre>` o `<hex> *<nombre>`).
pub fn huella_en_sumas(sumas: &str, nombre: &str) -> Option<[u8; 32]> {
    sumas.lines().find_map(|l| {
        let (hex, resto) = l.trim().split_once(char::is_whitespace)?;
        let archivo = resto.trim().trim_start_matches('*');
        archivo.eq_ignore_ascii_case(nombre).then(|| hex32(hex)).flatten()
    })
}

/// La huella con la que se comprueba el instalador.
fn huella_esperada(inst: &Instalador) -> Result<[u8; 32], Error> {
    if let Some(h) = inst.sha256 {
        return Ok(h);
    }
    let Some(url) = &inst.sumas else {
        return Err(Error::Huella("the release has no checksum for the installer".into()));
    };
    let texto = agente()
        .get(url)
        .timeout(ESPERA_API)
        .call()
        .map_err(|e| Error::Red(e.to_string()))?
        .into_string()
        .map_err(|e| Error::Red(e.to_string()))?;
    huella_en_sumas(&texto, &inst.nombre)
        .ok_or_else(|| Error::Huella("SHA256SUMS.txt does not list the installer".into()))
}

/// La carpeta de las descargas (dentro de `data`).
pub fn carpeta() -> PathBuf {
    chiaki_settings::app_paths::path_for("actualizaciones")
}

/// Borra los instaladores bajados antes (al empezar: ya no hacen falta).
pub fn limpiar() {
    let Ok(lista) = std::fs::read_dir(carpeta()) else {
        return;
    };
    for e in lista.flatten() {
        let _ = std::fs::remove_file(e.path());
    }
}

/// Baja el instalador a [`carpeta`] y comprueba su SHA-256. `avance(bajado, total)` se llama
/// mientras baja. Bloquea: llamar en un hilo de fondo.
pub fn descargar(inst: &Instalador, avance: &dyn Fn(u64, u64)) -> Result<PathBuf, Error> {
    if !inst.url.starts_with(DESCARGAS) {
        return Err(Error::Formato("the installer is not on the releases page".into()));
    }
    let esperada = huella_esperada(inst)?;
    let dir = carpeta();
    std::fs::create_dir_all(&dir)?;
    let final_ = dir.join(&inst.nombre);
    let parcial = dir.join(format!("{}.parcial", inst.nombre));

    let resp = agente()
        .get(&inst.url)
        .timeout(Duration::from_secs(30 * 60))
        .call()
        .map_err(|e| Error::Red(e.to_string()))?;
    let total = resp
        .header("Content-Length")
        .and_then(|l| l.parse::<u64>().ok())
        .unwrap_or(inst.tam);
    if total > TAM_MAXIMO {
        return Err(Error::Formato(format!("{total} bytes is too big")));
    }
    let mut lector = resp.into_reader().take(TAM_MAXIMO + 1);
    let mut archivo = std::fs::File::create(&parcial)?;
    let mut hash = Sha256::new();
    let mut bajado = 0u64;
    let mut buf = vec![0u8; 256 * 1024];
    let r: Result<(), Error> = (|| {
        loop {
            let n = lector.read(&mut buf).map_err(|e| Error::Red(e.to_string()))?;
            if n == 0 {
                break;
            }
            bajado += n as u64;
            if bajado > TAM_MAXIMO {
                return Err(Error::Formato("the download is too big".into()));
            }
            hash.update(&buf[..n]);
            archivo.write_all(&buf[..n])?;
            avance(bajado, total);
        }
        archivo.sync_all()?;
        Ok(())
    })();
    drop(archivo);
    if let Err(e) = r {
        let _ = std::fs::remove_file(&parcial);
        return Err(e);
    }
    if inst.tam > 0 && bajado != inst.tam {
        let _ = std::fs::remove_file(&parcial);
        return Err(Error::Formato(format!(
            "got {bajado} bytes, the release says {}",
            inst.tam
        )));
    }
    let obtenida: [u8; 32] = hash.finalize().into();
    if obtenida != esperada {
        let _ = std::fs::remove_file(&parcial);
        return Err(Error::Huella("the installer does not match its checksum".into()));
    }
    let _ = std::fs::remove_file(&final_);
    std::fs::rename(&parcial, &final_)?;
    Ok(final_)
}

/// Cómo está puesto este Axolot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Instalacion {
    /// Con el instalador (o el `.msi`) para tu usuario: se actualiza en silencio.
    Usuario,
    /// Para todos los usuarios: el instalador pide permiso de administrador.
    Todos,
    /// La carpeta del zip (u otra copia): no se toca.
    Portatil,
}

impl Instalacion {
    /// ¿Se puede poner la versión nueva sin preguntar nada?
    pub fn en_silencio(self) -> bool {
        self == Instalacion::Usuario
    }
}

/// Mismo lugar (sin distinguir mayúsculas ni la barra del final, como Windows).
#[cfg(windows)]
fn misma_carpeta(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| {
        p.to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .replace('/', "\\")
            .to_lowercase()
    };
    norm(a) == norm(b)
}

/// Mira dónde está el exe que corre y si es el que registró el instalador.
#[cfg(windows)]
pub fn instalacion() -> Instalacion {
    const CLAVE: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Axolot";
    let Some(aqui) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    else {
        return Instalacion::Portatil;
    };
    let registrada = |raiz: &windows_registry::Key| {
        raiz.open(CLAVE)
            .and_then(|k| k.get_string("InstallLocation"))
            .is_ok_and(|c| misma_carpeta(Path::new(&c), &aqui))
    };
    if registrada(windows_registry::CURRENT_USER) {
        return Instalacion::Usuario;
    }
    if registrada(windows_registry::LOCAL_MACHINE) {
        return Instalacion::Todos;
    }
    // El `.msi` en su carpeta de siempre (su entrada del registro va con otro nombre).
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        if misma_carpeta(&Path::new(&local).join("Programs").join("Axolot"), &aqui) {
            return Instalacion::Usuario;
        }
    }
    if let Some(pf) = std::env::var_os("ProgramFiles") {
        if misma_carpeta(&Path::new(&pf).join("Axolot"), &aqui) {
            return Instalacion::Todos;
        }
    }
    Instalacion::Portatil
}

/// Fuera de Windows no hay instalador: la página de la versión.
#[cfg(not(windows))]
pub fn instalacion() -> Instalacion {
    Instalacion::Portatil
}

/// Extra (plus): los instaladores a probar, en orden, para poner la versión nueva así (`modo`).
/// Si uno sale con [`LIGERO_NO_SIRVE`], se sigue con el próximo. Vacío: no se puede poner
/// desde la app (se abre la página de la versión).
pub fn a_probar(n: &Nueva, modo: Instalacion) -> Vec<Instalador> {
    a_probar_en_esta_plataforma(n, modo)
}

/// Windows: para tu usuario, la actualización liviana primero (si la versión la trae) y el
/// instalador completo si esa no sirve. Para todos, el completo: abre su ventana y pide permiso
/// de administrador (la liviana no ahorraría nada ahí: el permiso se pide igual).
#[cfg(windows)]
fn a_probar_en_esta_plataforma(n: &Nueva, modo: Instalacion) -> Vec<Instalador> {
    let Some(completo) = n.instalador.clone() else {
        return Vec::new();
    };
    match modo {
        Instalacion::Portatil => Vec::new(),
        Instalacion::Todos => vec![completo],
        Instalacion::Usuario => n.ligero.iter().cloned().chain([completo]).collect(),
    }
}

/// Fuera de Windows todavía no hay instalador que poner desde la app (`instalacion()` dice
/// `Portatil`): lo de Linux va aquí.
#[cfg(not(windows))]
fn a_probar_en_esta_plataforma(_n: &Nueva, _modo: Instalacion) -> Vec<Instalador> {
    Vec::new()
}

/// Donde el instalador deja «Actualizar automáticamente al abrir» (`HKCU`), hasta que Axolot
/// lo pasa a sus ajustes ([`tomar_eleccion_del_instalador`]).
pub const CLAVE_ELECCION: &str = r"Software\Axolot";
pub const VALOR_ELECCION: &str = "ActualizarAlAbrir";

/// Lo que se eligió en el instalador, si quedó algo sin tomar; lo borra (se toma una vez).
#[cfg(windows)]
pub fn tomar_eleccion_del_instalador() -> Option<bool> {
    let v = windows_registry::CURRENT_USER
        .open(CLAVE_ELECCION)
        .and_then(|k| k.get_u32(VALOR_ELECCION))
        .ok()?;
    if let Ok(k) = windows_registry::CURRENT_USER.create(CLAVE_ELECCION) {
        let _ = k.remove_value(VALOR_ELECCION);
    }
    Some(v != 0)
}

#[cfg(not(windows))]
pub fn tomar_eleccion_del_instalador() -> Option<bool> {
    None
}

/// Corre el instalador en silencio (sin ventanas) y espera a que termine. Solo para la
/// instalación de tu usuario ([`Instalacion::Usuario`]).
#[cfg(windows)]
pub fn instalar_en_silencio(instalador: &Path) -> Result<(), Error> {
    use std::os::windows::process::CommandExt;
    const SIN_VENTANA: u32 = 0x0800_0000;
    let estado = std::process::Command::new(instalador)
        .arg("--silencioso")
        .creation_flags(SIN_VENTANA)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()?;
    match estado.code() {
        Some(0) => Ok(()),
        Some(c) => Err(Error::Instalador(c)),
        None => Err(Error::Instalador(-1)),
    }
}

#[cfg(not(windows))]
pub fn instalar_en_silencio(_instalador: &Path) -> Result<(), Error> {
    Err(Error::Io(std::io::Error::other("no installer on this system")))
}

/// Abre el instalador con su ventana (la instalación para todos: pide permiso ahí).
pub fn abrir_instalador(instalador: &Path) -> Result<(), Error> {
    std::process::Command::new(instalador).spawn()?;
    Ok(())
}

/// Abre Axolot otra vez (el exe nuevo, en la misma carpeta) con los mismos argumentos.
/// Quien llama cierra la app después.
pub fn reabrir() -> Result<(), Error> {
    let exe = std::env::current_exe()?;
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    std::process::Command::new(exe).args(args).spawn()?;
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn versiones() {
        assert_eq!(comparar("1.2.0", "1.1.0"), Some(Ordering::Greater));
        assert_eq!(comparar("v1.10.0", "1.9.3"), Some(Ordering::Greater));
        assert_eq!(comparar("1.1", "1.1.0"), Some(Ordering::Equal));
        assert_eq!(comparar("1.2.0", "1.2.0-beta.1"), Some(Ordering::Greater));
        assert_eq!(comparar("1.2.0-beta.1", "1.2.0"), Some(Ordering::Less));
        assert_eq!(comparar("1.0.9", "1.1.0"), Some(Ordering::Less));
        assert_eq!(comparar("nightly", "1.1.0"), None);
        assert_eq!(comparar("", "1.1.0"), None);
    }

    const HEX: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

    fn respuesta(tag: &str, digest: bool) -> String {
        let digest = if digest {
            format!(r#","digest":"sha256:{HEX}""#)
        } else {
            String::new()
        };
        format!(
            r#"{{"tag_name":"{tag}","draft":false,"prerelease":false,
            "html_url":"https://github.com/Josue2727/Axolot/releases/tag/{tag}",
            "assets":[
              {{"name":"axolot-{tag}-windows.zip","size":10,
                "browser_download_url":"https://github.com/Josue2727/Axolot/releases/download/{tag}/axolot-{tag}-windows.zip"}},
              {{"name":"axolot-arm64-setup-1.2.0.exe","size":1234{digest},
                "browser_download_url":"https://github.com/Josue2727/Axolot/releases/download/{tag}/axolot-arm64-setup-1.2.0.exe"}},
              {{"name":"axolot-setup-1.2.0.exe","size":1234{digest},
                "browser_download_url":"https://github.com/Josue2727/Axolot/releases/download/{tag}/axolot-setup-1.2.0.exe"}},
              {{"name":"SHA256SUMS.txt","size":200,
                "browser_download_url":"https://github.com/Josue2727/Axolot/releases/download/{tag}/SHA256SUMS.txt"}}
            ]}}"#
        )
    }

    #[test]
    fn una_version_nueva_con_su_instalador() {
        let n = interpretar(&respuesta("v1.2.0", true), "1.1.0").unwrap().unwrap();
        assert_eq!(n.version, "1.2.0");
        assert_eq!(n.pagina, "https://github.com/Josue2727/Axolot/releases/tag/v1.2.0");
        let i = n.instalador.unwrap();
        assert_eq!(i.nombre, format!("{PREFIJO_INSTALADOR}-1.2.0.exe"));
        assert_eq!(i.tam, 1234);
        assert_eq!(i.sha256, hex32(HEX));
        assert!(i.sumas.unwrap().ends_with("/SHA256SUMS.txt"));
    }

    /// La 1.2 en adelante: además del completo, la actualización liviana.
    fn respuesta_con_ligero(tag: &str) -> String {
        respuesta(tag, true).replace(
            r#"{"name":"SHA256SUMS.txt""#,
            &format!(
                r#"{{"name":"axolot-arm64-actualizacion-1.2.0.exe","size":99,"digest":"sha256:{HEX}",
                "browser_download_url":"https://github.com/Josue2727/Axolot/releases/download/{tag}/axolot-arm64-actualizacion-1.2.0.exe"}},
              {{"name":"axolot-actualizacion-1.2.0.exe","size":99,"digest":"sha256:{HEX}",
                "browser_download_url":"https://github.com/Josue2727/Axolot/releases/download/{tag}/axolot-actualizacion-1.2.0.exe"}},
              {{"name":"SHA256SUMS.txt""#
            ),
        )
    }

    #[test]
    fn la_liviana_aparte_del_completo() {
        let n = interpretar(&respuesta_con_ligero("v1.2.0"), "1.1.0").unwrap().unwrap();
        assert_eq!(n.instalador.as_ref().unwrap().nombre, format!("{PREFIJO_INSTALADOR}-1.2.0.exe"));
        let l = n.ligero.as_ref().unwrap();
        assert_eq!(l.nombre, format!("{PREFIJO_LIGERO}-1.2.0.exe"));
        assert_eq!((l.tam, l.sha256), (99, hex32(HEX)));
        assert!(l.sumas.as_ref().unwrap().ends_with("/SHA256SUMS.txt"));
        // Sin la liviana (las versiones de antes), solo el completo.
        let n = interpretar(&respuesta("v1.2.0", true), "1.1.0").unwrap().unwrap();
        assert_eq!(n.ligero, None);
    }

    /// Lo que hacen la 1.0 y la 1.1 con los activos de una versión: el primer filtro de
    /// `interpretar` antes de la liviana. Tienen que seguir eligiendo el completo, and never the
    /// Windows on Arm one.
    #[test]
    fn la_1_0_y_la_1_1_no_eligen_la_liviana() {
        let v: serde_json::Value = serde_json::from_str(&respuesta_con_ligero("v1.2.0")).unwrap();
        let elegido = v["assets"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|a| {
                a["name"].as_str().is_some_and(|n| {
                    let n = n.to_ascii_lowercase();
                    n.starts_with("axolot-setup") && n.ends_with(".exe")
                })
            })
            .max_by_key(|a| a["name"].as_str().is_some_and(|n| n.contains("1.2.0")))
            .and_then(|a| a["name"].as_str());
        assert_eq!(elegido, Some("axolot-setup-1.2.0.exe"));
    }

    #[test]
    fn que_se_prueba_para_poner_la_version() {
        let n = interpretar(&respuesta_con_ligero("v1.2.0"), "1.1.0").unwrap().unwrap();
        let nombres = |modo| a_probar(&n, modo).into_iter().map(|i| i.nombre).collect::<Vec<_>>();
        assert!(nombres(Instalacion::Portatil).is_empty());
        if cfg!(windows) {
            let (completo, ligero) = (format!("{PREFIJO_INSTALADOR}-1.2.0.exe"), format!("{PREFIJO_LIGERO}-1.2.0.exe"));
            assert_eq!(nombres(Instalacion::Usuario), [ligero, completo.clone()]);
            assert_eq!(nombres(Instalacion::Todos), [completo]);
        }
        // Sin el completo no se prueba la liviana sola.
        let mut sin = n.clone();
        sin.instalador = None;
        assert!(a_probar(&sin, Instalacion::Usuario).is_empty());
    }

    #[test]
    fn la_misma_o_una_vieja_no_es_nueva() {
        assert_eq!(interpretar(&respuesta("v1.1.0", true), "1.1.0").unwrap(), None);
        assert_eq!(interpretar(&respuesta("v1.0.0", true), "1.1.0").unwrap(), None);
    }

    #[test]
    fn borradores_y_pruebas_no_cuentan() {
        let r = respuesta("v9.0.0", true).replace(r#""draft":false"#, r#""draft":true"#);
        assert_eq!(interpretar(&r, "1.1.0").unwrap(), None);
        let r = respuesta("v9.0.0", true).replace(r#""prerelease":false"#, r#""prerelease":true"#);
        assert_eq!(interpretar(&r, "1.1.0").unwrap(), None);
    }

    #[test]
    fn sin_digest_queda_la_lista_de_sumas() {
        let i = interpretar(&respuesta("v1.2.0", false), "1.1.0")
            .unwrap()
            .unwrap()
            .instalador
            .unwrap();
        assert_eq!(i.sha256, None);
        assert!(i.sumas.is_some());
    }

    #[test]
    fn un_instalador_de_otro_lado_no_se_usa() {
        let r = respuesta("v1.2.0", true).replace(
            "https://github.com/Josue2727/Axolot/releases/download/v1.2.0/axolot-",
            "https://example.com/axolot-",
        );
        let n = interpretar(&r, "1.1.0").unwrap().unwrap();
        assert_eq!(n.instalador, None);
        // Una página de otro lado tampoco: se arma la de la versión.
        let r = respuesta("v1.2.0", true).replace(
            r#""html_url":"https://github.com/Josue2727/Axolot/releases/tag/v1.2.0""#,
            r#""html_url":"https://example.com/""#,
        );
        let n = interpretar(&r, "1.1.0").unwrap().unwrap();
        assert_eq!(n.pagina, "https://github.com/Josue2727/Axolot/releases/tag/v1.2.0");
    }

    #[test]
    fn respuestas_raras() {
        assert!(interpretar("no es json", "1.1.0").is_err());
        assert!(interpretar(r#"{"tag_name":"nightly"}"#, "1.1.0").is_err());
        assert!(interpretar(r#"{"assets":[]}"#, "1.1.0").is_err());
        // Sin instaladores: la versión igual se avisa (con su página).
        let n = interpretar(r#"{"tag_name":"v2.0.0"}"#, "1.1.0").unwrap().unwrap();
        assert_eq!(n.instalador, None);
        assert_eq!(n.pagina, "https://github.com/Josue2727/Axolot/releases/tag/v2.0.0");
    }

    #[test]
    fn tag_sin_v() {
        // Desde la 1.0.0 pública los tags van sin «v» (`1.0.1`); los viejos con «v» siguen valiendo.
        let n = interpretar(r#"{"tag_name":"1.0.1"}"#, "1.0.0").unwrap().unwrap();
        assert_eq!(n.version, "1.0.1");
        assert_eq!(n.pagina, "https://github.com/Josue2727/Axolot/releases/tag/1.0.1");
        assert!(interpretar(r#"{"tag_name":"1.0.0"}"#, "1.0.0").unwrap().is_none());
    }

    #[test]
    fn sumas() {
        let texto = format!("{HEX}  axolot-1.2.0-windows.zip\n{HEX} *axolot-setup-1.2.0.exe\n");
        assert_eq!(huella_en_sumas(&texto, "axolot-setup-1.2.0.exe"), hex32(HEX));
        assert_eq!(huella_en_sumas(&texto, "otro.exe"), None);
        assert_eq!(huella_en_sumas("basura", "axolot-setup-1.2.0.exe"), None);
    }

    #[test]
    fn hex() {
        assert!(hex32(HEX).is_some());
        assert!(hex32(&HEX[..63]).is_none());
        assert!(hex32(&HEX.replace('9', "z")).is_none());
        // Un carácter de varios bytes no rompe el corte.
        assert!(hex32(&format!("é{}", &HEX[2..])).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn carpetas_iguales_como_en_windows() {
        assert!(misma_carpeta(Path::new(r"C:\Users\A\Axolot\"), Path::new(r"c:\users\a\axolot")));
        assert!(misma_carpeta(Path::new("C:/X/Axolot"), Path::new(r"C:\X\Axolot")));
        assert!(!misma_carpeta(Path::new(r"C:\X\Axolot2"), Path::new(r"C:\X\Axolot")));
    }
}
