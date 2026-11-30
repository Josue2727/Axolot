//! Instalar, quitar, activar y desactivar extensiones en la carpeta de extensiones
//! (`<datos>/extensiones/<id>/`, ver [`carpeta`]).
//!
//! - Instalar escribe en una carpeta temporal de la misma carpeta (`.instalando-…`), la vuelve a
//!   leer como si ya estuviera instalada y solo entonces la renombra a `<id>`. Si algo falla, la
//!   temporal se borra y no queda nada a medias. Los restos de una instalación cortada (un
//!   apagón) se borran al arrancar.
//! - Junto a los archivos queda `.instalacion.toml`: de dónde vino, qué capacidades se
//!   aceptaron y el tamaño y el CRC de cada archivo. Si después cambia algo, la extensión queda
//!   como dañada y no se carga.
//! - Actualizar (el mismo id con una versión mayor) escribe la nueva igual, aparta la anterior y
//!   pone la nueva en su lugar; si algo falla, vuelve la anterior. Sus datos (`.datos/<id>/`)
//!   quedan; su código compilado (`.cache/<id>.*`) se borra.
//! - Quitar solo borra `extensiones/<id>` (y sus datos y su caché), con un id válido y si es una
//!   carpeta de verdad (no un enlace ni una unión).
//! - Las desactivadas se guardan en `extensiones/estado.toml`, no en los ajustes de la app.
//!
//! Las carpetas `.datos` y `.cache` empiezan por `.`, así que nunca chocan con un id.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::manifiesto::{self, Capacidad};
use crate::marca;
use crate::paquete::{Paquete, Problema};

/// Cuántas extensiones se pueden tener instaladas.
pub const MAX_INSTALADAS: usize = 100;
/// El registro de la instalación, dentro de la carpeta de cada extensión. Empieza por `.`, así
/// que ningún paquete puede traer uno propio.
pub const REGISTRO: &str = ".instalacion.toml";
/// Qué extensiones están desactivadas.
pub const ESTADO: &str = "estado.toml";

/// Los datos propios de cada extensión (su almacén y los valores de sus ajustes).
pub const DATOS: &str = ".datos";
/// El código ya compilado por la app (nunca viene en un paquete).
pub const CACHE: &str = ".cache";

const PREFIJO_INSTALANDO: &str = ".instalando-";
const PREFIJO_BORRANDO: &str = ".borrando-";

/// La carpeta de las extensiones (`extensiones` en la carpeta de datos).
pub fn carpeta() -> PathBuf {
    chiaki_settings::app_paths::path_for(marca::CARPETA)
}

/// La carpeta de los datos de `id` dentro de `base` (no la crea).
pub fn datos_en(base: &Path, id: &str) -> PathBuf {
    base.join(DATOS).join(id)
}

/// [`datos_en`] en la carpeta de extensiones.
pub fn datos(id: &str) -> PathBuf {
    datos_en(&carpeta(), id)
}

/// La carpeta del código compilado dentro de `base`.
pub fn cache_en(base: &Path) -> PathBuf {
    base.join(CACHE)
}

/// Borra el código compilado de `id` (`.cache/<id>.<…>`; el `.` no puede ir en un id, así que
/// no toca el de otra extensión).
pub fn borrar_cache_en(base: &Path, id: &str) {
    let Ok(leer) = fs::read_dir(cache_en(base)) else {
        return;
    };
    let prefijo = format!("{id}.");
    for e in leer.flatten() {
        let nombre = e.file_name();
        if nombre.to_str().is_some_and(|n| n.starts_with(&prefijo))
            && e.file_type().is_ok_and(|t| t.is_file())
        {
            let _ = fs::remove_file(e.path());
        }
    }
}

/// Borra los datos de `id` en `base`, si son una carpeta de verdad.
fn borrar_datos_en(base: &Path, id: &str) {
    let dir = datos_en(base, id);
    if fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
        if let Err(e) = fs::remove_dir_all(&dir) {
            tracing::warn!("extensions: could not remove the data of {id}: {e}");
        }
    }
}

/// De dónde vino una extensión.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origen {
    /// Instalada desde un archivo, sin verificar.
    Archivo,
}

impl Origen {
    fn id(self) -> &'static str {
        match self {
            Origen::Archivo => "archivo",
        }
    }
}

/// Un archivo instalado, como lo apunta el registro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivoInstalado {
    pub ruta: String,
    pub tamano: u64,
    pub crc: u32,
}

/// Lo que dice `.instalacion.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registro {
    pub id: String,
    pub version: String,
    pub origen: String,
    /// Las capacidades que se aceptaron al instalar.
    pub capacidades: Vec<Capacidad>,
    pub archivos: Vec<ArchivoInstalado>,
}

impl Registro {
    fn texto(&self, instalada: u64) -> String {
        use toml::Value;
        let mut t = toml::Table::new();
        t.insert("formato".into(), Value::Integer(1));
        t.insert("id".into(), Value::String(self.id.clone()));
        t.insert("version".into(), Value::String(self.version.clone()));
        t.insert("origen".into(), Value::String(self.origen.clone()));
        t.insert(
            "capacidades".into(),
            Value::Array(
                self.capacidades
                    .iter()
                    .map(|c| Value::String(c.id().into()))
                    .collect(),
            ),
        );
        t.insert("instalada".into(), Value::Integer(instalada as i64));
        let archivos = self
            .archivos
            .iter()
            .map(|a| {
                let mut f = toml::Table::new();
                f.insert("ruta".into(), Value::String(a.ruta.clone()));
                f.insert("tamano".into(), Value::Integer(a.tamano as i64));
                f.insert("crc".into(), Value::Integer(i64::from(a.crc)));
                Value::Table(f)
            })
            .collect();
        t.insert("archivos".into(), Value::Array(archivos));
        format!(
            "# Written by the app when this extension was installed. Don't edit it: if the files\n\
             # change, the extension is shown as damaged and is not loaded.\n{t}"
        )
    }

    /// Lee el registro de `dir`. Cualquier cosa rara es [`Problema::SinRegistro`].
    pub fn leer(dir: &Path) -> Result<Registro, Problema> {
        let ruta = dir.join(REGISTRO);
        let meta = fs::symlink_metadata(&ruta).map_err(|_| Problema::SinRegistro)?;
        if !meta.is_file() || meta.len() > 256 * 1024 {
            return Err(Problema::SinRegistro);
        }
        let texto = fs::read_to_string(&ruta).map_err(|_| Problema::SinRegistro)?;
        let t = manifiesto::tabla_toml(&texto).map_err(|_| Problema::SinRegistro)?;
        let texto_de = |c: &str| t.get(c).and_then(toml::Value::as_str).map(str::to_owned);
        let id = texto_de("id").ok_or(Problema::SinRegistro)?;
        let version = texto_de("version").ok_or(Problema::SinRegistro)?;
        let origen = texto_de("origen").ok_or(Problema::SinRegistro)?;
        let capacidades = t
            .get("capacidades")
            .and_then(toml::Value::as_array)
            .ok_or(Problema::SinRegistro)?
            .iter()
            .map(|v| v.as_str().and_then(Capacidad::de).ok_or(Problema::SinRegistro))
            .collect::<Result<Vec<_>, _>>()?;
        let archivos = t
            .get("archivos")
            .and_then(toml::Value::as_array)
            .ok_or(Problema::SinRegistro)?
            .iter()
            .map(|v| {
                let f = v.as_table()?;
                Some(ArchivoInstalado {
                    ruta: f.get("ruta")?.as_str()?.to_owned(),
                    tamano: u64::try_from(f.get("tamano")?.as_integer()?).ok()?,
                    crc: u32::try_from(f.get("crc")?.as_integer()?).ok()?,
                })
            })
            .collect::<Option<Vec<_>>>()
            .ok_or(Problema::SinRegistro)?;
        Ok(Registro { id, version, origen, capacidades, archivos })
    }
}

/// Qué hace instalar un paquete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    /// No hay otra con su id.
    Nueva,
    /// Hay una versión anterior: se cambia por esta y se conservan sus datos.
    Actualizar {
        /// La versión instalada.
        version: semver::Version,
        /// Lo que pide y no se había aceptado (hay que volver a preguntar).
        nuevas: Vec<Capacidad>,
        /// El autor de la instalada (el diálogo avisa si cambia).
        autor: String,
    },
}

/// ¿Se puede instalar `p` en `base`, y cómo? Con el mismo id solo si es una versión mayor de
/// una extensión que está bien instalada.
pub fn comprobar_en(base: &Path, p: &Paquete) -> Result<Plan, Problema> {
    let id = &p.manifiesto.id;
    let dir = base.join(id);
    match fs::symlink_metadata(&dir) {
        Err(_) => {}
        Ok(m) if !m.is_dir() => return Err(Problema::YaInstalada(id.clone())),
        Ok(_) => {
            // Solo se actualiza una que está bien: con su registro y su manifiesto.
            let (registro, instalado) = crate::registro::comprobar(&dir, id)
                .map_err(|_| Problema::YaInstalada(id.clone()))?;
            if p.manifiesto.version <= instalado.version {
                return Err(Problema::VersionNoNueva {
                    instalada: instalado.version.to_string(),
                    nueva: p.manifiesto.version.to_string(),
                });
            }
            let nuevas = p
                .manifiesto
                .capacidades
                .iter()
                .copied()
                .filter(|c| !registro.capacidades.contains(c))
                .collect();
            return Ok(Plan::Actualizar { version: instalado.version, nuevas, autor: instalado.autor });
        }
    }
    if ids_en(base).len() >= MAX_INSTALADAS {
        return Err(Problema::DemasiadasInstaladas);
    }
    Ok(Plan::Nueva)
}

/// [`comprobar_en`] en la carpeta de extensiones.
pub fn comprobar(p: &Paquete) -> Result<Plan, Problema> {
    comprobar_en(&carpeta(), p)
}

/// Los ids de las carpetas de `base` que pueden ser extensiones, en orden.
pub(crate) fn ids_en(base: &Path) -> Vec<String> {
    let Ok(leer) = fs::read_dir(base) else {
        return Vec::new();
    };
    let mut ids: Vec<String> = leer
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().to_str().map(str::to_owned))
        .filter(|n| manifiesto::id_valido(n))
        .collect();
    ids.sort();
    ids
}

/// Un nombre para una carpeta temporal que no choca con nada.
fn temporal(base: &Path, prefijo: &str, id: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    base.join(format!("{prefijo}{id}-{}-{nanos}", std::process::id()))
}

/// Renombra `de` a `a`, reintentando un poco si el antivirus o el indexador tienen algo abierto.
fn renombrar(de: &Path, a: &Path) -> io::Result<()> {
    let mut intento = 0;
    loop {
        match fs::rename(de, a) {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied && intento < 10 => {
                intento += 1;
                std::thread::sleep(Duration::from_millis(50 * intento));
            }
            r => return r,
        }
    }
}

/// Instala `p` (ya comprobado con [`crate::paquete::analizar`]) en la carpeta de extensiones.
/// Devuelve dónde quedó.
pub fn instalar(p: &Paquete, origen: Origen) -> Result<PathBuf, Problema> {
    instalar_en(&carpeta(), p, origen)
}

/// [`instalar`] en otra carpeta.
pub fn instalar_en(base: &Path, p: &Paquete, origen: Origen) -> Result<PathBuf, Problema> {
    let id = &p.manifiesto.id;
    // El paquete ya se comprobó, pero el id va a ser una carpeta: se vuelve a mirar.
    if !manifiesto::id_valido(id) {
        return Err(Problema::Manifiesto(manifiesto::ErrorManifiesto::Invalido("id")));
    }
    fs::create_dir_all(base).map_err(Problema::Escribir)?;
    let plan = comprobar_en(base, p)?;
    let destino = base.join(id);
    let tmp = temporal(base, PREFIJO_INSTALANDO, id);
    fs::create_dir(&tmp).map_err(Problema::Escribir)?;
    let hecho = escribir(&tmp, p, origen).and_then(|()| {
        // Se lee como si ya estuviera instalada: lo que no cargue no se instala.
        let leida = crate::registro::leer_instalada(&tmp, id, false);
        match leida.estado {
            crate::registro::Estado::Activa => Ok(()),
            crate::registro::Estado::Danada(problema) => Err(problema),
            otro => Err(Problema::Escribir(io::Error::other(format!(
                "unexpected state after writing: {otro:?}"
            )))),
        }
    });
    let hecho = hecho.and_then(|()| match &plan {
        Plan::Nueva => {
            // Otra instalación pudo ganar entre medio (y en Linux `rename` pisa una carpeta
            // vacía).
            if fs::symlink_metadata(&destino).is_ok() {
                return Err(Problema::YaInstalada(id.clone()));
            }
            renombrar(&tmp, &destino).map_err(Problema::Escribir)
        }
        Plan::Actualizar { .. } => cambiar(base, &tmp, &destino, id),
    });
    match hecho {
        Ok(()) => {
            match &plan {
                // Si estaba desactivada de antes (se quitó a mano), vuelve activa.
                Plan::Nueva => {
                    let _ = fijar_activa_en(base, id, true);
                    tracing::info!(
                        "extensions: installed {id} {} ({} files)",
                        p.manifiesto.version,
                        p.archivos.len()
                    );
                }
                // Actualizada: queda como estaba (activa o apagada), sin su código compilado.
                Plan::Actualizar { version, .. } => {
                    borrar_cache_en(base, id);
                    tracing::info!(
                        "extensions: updated {id} {version} -> {} ({} files)",
                        p.manifiesto.version,
                        p.archivos.len()
                    );
                }
            }
            Ok(destino)
        }
        Err(e) => {
            let _ = fs::remove_dir_all(&tmp);
            tracing::warn!("extensions: could not install {id}: {e}");
            Err(e)
        }
    }
}

/// Cambia la instalada (`destino`) por la nueva (`tmp`): aparta la instalada, pone la nueva y,
/// si eso falla, vuelve a poner la instalada.
fn cambiar(base: &Path, tmp: &Path, destino: &Path, id: &str) -> Result<(), Problema> {
    let apartada = temporal(base, PREFIJO_BORRANDO, id);
    renombrar(destino, &apartada).map_err(Problema::Escribir)?;
    if let Err(e) = renombrar(tmp, destino) {
        if let Err(e2) = renombrar(&apartada, destino) {
            tracing::error!("extensions: could not put {id} back after a failed update: {e2}");
        }
        return Err(Problema::Escribir(e));
    }
    if let Err(e) = fs::remove_dir_all(&apartada) {
        tracing::warn!("extensions: the old version of {id} stays until next start: {e}");
    }
    Ok(())
}

fn escribir(tmp: &Path, p: &Paquete, origen: Origen) -> Result<(), Problema> {
    let mut archivos = Vec::with_capacity(p.archivos.len());
    for a in &p.archivos {
        // Las rutas ya se comprobaron (partes seguras, hasta una carpeta); se vuelven a mirar
        // antes de tocar el disco.
        let partes: Vec<&str> = a.ruta.split('/').collect();
        if partes.len() > 2 || !partes.iter().all(|c| crate::paquete::componente_seguro(c)) {
            return Err(Problema::RutaInsegura(a.ruta.clone()));
        }
        let mut ruta = tmp.to_path_buf();
        for (i, parte) in partes.iter().enumerate() {
            ruta.push(parte);
            if i + 1 < partes.len() {
                match fs::create_dir(&ruta) {
                    Err(e) if e.kind() != io::ErrorKind::AlreadyExists => {
                        return Err(Problema::Escribir(e))
                    }
                    _ => {}
                }
            }
        }
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&ruta)
            .map_err(Problema::Escribir)?;
        f.write_all(&a.bytes).map_err(Problema::Escribir)?;
        f.sync_all().map_err(Problema::Escribir)?;
        archivos.push(ArchivoInstalado {
            ruta: a.ruta.clone(),
            tamano: a.bytes.len() as u64,
            crc: crc32fast::hash(&a.bytes),
        });
    }
    let registro = Registro {
        id: p.manifiesto.id.clone(),
        version: p.manifiesto.version.to_string(),
        origen: origen.id().into(),
        capacidades: p.manifiesto.capacidades.clone(),
        archivos,
    };
    let ahora = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(tmp.join(REGISTRO))
        .map_err(Problema::Escribir)?;
    f.write_all(registro.texto(ahora).as_bytes())
        .and_then(|()| f.sync_all())
        .map_err(Problema::Escribir)
}

/// Quita la extensión `id`.
pub fn desinstalar(id: &str) -> Result<(), Problema> {
    desinstalar_en(&carpeta(), id)
}

/// [`desinstalar`] en otra carpeta. Solo borra `base/<id>`, y solo si `id` es un id válido y es
/// una carpeta de verdad: con un enlace o una unión no hace nada.
pub fn desinstalar_en(base: &Path, id: &str) -> Result<(), Problema> {
    if !manifiesto::id_valido(id) {
        return Err(Problema::NoInstalada(id.to_owned()));
    }
    let dir = base.join(id);
    match fs::symlink_metadata(&dir) {
        // `symlink_metadata` no sigue enlaces: un enlace o una unión no es `is_dir`.
        Ok(m) if m.is_dir() => {}
        _ => return Err(Problema::NoInstalada(id.to_owned())),
    }
    // Primero se aparta (así, si se corta a medias, al arrancar se termina de borrar y no queda
    // una extensión rota), y después se borra.
    let apartada = temporal(base, PREFIJO_BORRANDO, id);
    renombrar(&dir, &apartada).map_err(Problema::Escribir)?;
    if let Err(e) = fs::remove_dir_all(&apartada) {
        tracing::warn!("extensions: {id} uninstalled but some files stay until next start: {e}");
    }
    // Sus datos y su código compilado se van con ella.
    borrar_datos_en(base, id);
    borrar_cache_en(base, id);
    let _ = fijar_activa_en(base, id, true);
    tracing::info!("extensions: uninstalled {id}");
    Ok(())
}

/// Borra lo que quedó de una instalación o un borrado cortados.
pub(crate) fn limpiar_restos(base: &Path) {
    let Ok(leer) = fs::read_dir(base) else {
        return;
    };
    for e in leer.flatten() {
        let nombre = e.file_name();
        let Some(nombre) = nombre.to_str() else {
            continue;
        };
        if nombre.starts_with(PREFIJO_INSTALANDO) || nombre.starts_with(PREFIJO_BORRANDO) {
            // `remove_dir_all` no sigue enlaces: si fuera uno, solo se quita el enlace.
            let r = if e.file_type().is_ok_and(|t| t.is_dir()) {
                fs::remove_dir_all(e.path())
            } else {
                fs::remove_file(e.path())
            };
            match r {
                Ok(()) => tracing::info!("extensions: removed leftover {nombre}"),
                Err(err) => tracing::warn!("extensions: could not remove leftover {nombre}: {err}"),
            }
        }
    }
}

/// Las desactivadas de `base` (de `estado.toml`).
pub(crate) fn desactivadas_en(base: &Path) -> Vec<String> {
    let ruta = base.join(ESTADO);
    let texto = match fs::symlink_metadata(&ruta) {
        Ok(m) if m.is_file() && m.len() <= 64 * 1024 => fs::read_to_string(&ruta).unwrap_or_default(),
        _ => return Vec::new(),
    };
    let Ok(t) = manifiesto::tabla_toml(&texto) else {
        tracing::warn!("extensions: {ESTADO} is damaged; all extensions start enabled");
        return Vec::new();
    };
    let mut ids: Vec<String> = t
        .get("desactivadas")
        .and_then(toml::Value::as_array)
        .map(|l| {
            l.iter()
                .filter_map(toml::Value::as_str)
                .filter(|s| manifiesto::id_valido(s))
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    ids.sort();
    ids.dedup();
    ids
}

/// Activa o desactiva `id` (no la recarga: eso es [`crate::registro::cargar`]).
pub fn fijar_activa(id: &str, activa: bool) -> io::Result<()> {
    fijar_activa_en(&carpeta(), id, activa)
}

/// [`fijar_activa`] en otra carpeta. Escribe `estado.toml` entero en un temporal y lo cambia
/// por el anterior, así nunca queda a medias.
pub fn fijar_activa_en(base: &Path, id: &str, activa: bool) -> io::Result<()> {
    // La interfaz y el hilo de las extensiones con código (que desactiva la que falla) pueden
    // escribirlo a la vez: de a uno, así ninguno pisa el cambio del otro.
    static ESCRIBIENDO: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _uno = ESCRIBIENDO.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut ids = desactivadas_en(base);
    let antes = ids.clone();
    ids.retain(|d| d != id);
    if !activa && manifiesto::id_valido(id) {
        ids.push(id.to_owned());
        ids.sort();
    }
    if ids == antes {
        return Ok(());
    }
    fs::create_dir_all(base)?;
    let mut t = toml::Table::new();
    t.insert(
        "desactivadas".into(),
        toml::Value::Array(ids.into_iter().map(toml::Value::String).collect()),
    );
    let tmp = base.join(format!("{ESTADO}.tmp"));
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(format!("# Extensions that are installed but turned off.\n{t}").as_bytes())?;
        f.sync_all()?;
    }
    renombrar(&tmp, &base.join(ESTADO))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paquete::analizar_bytes;
    use crate::paquete::pruebas::*;

    pub(crate) fn carpeta_temporal(nombre: &str) -> PathBuf {
        let c = std::env::temp_dir().join(format!(
            "axolot-ext-{}-{nombre}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        ));
        fs::create_dir_all(&c).unwrap();
        c
    }

    fn sin_temporales(base: &Path) -> bool {
        fs::read_dir(base).unwrap().flatten().all(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            !n.starts_with(PREFIJO_INSTALANDO) && !n.starts_with(PREFIJO_BORRANDO)
        })
    }

    #[test]
    fn instala_y_quita() {
        let base = carpeta_temporal("instala");
        let p = analizar_bytes(&zip_de(&archivos())).unwrap();
        let dir = instalar_en(&base, &p, Origen::Archivo).unwrap();
        assert_eq!(dir, base.join("prueba"));
        assert!(dir.join("temas/noche.toml").is_file());
        assert!(dir.join("fondos/cielo.png").is_file());
        let r = Registro::leer(&dir).unwrap();
        assert_eq!((r.id.as_str(), r.origen.as_str()), ("prueba", "archivo"));
        assert_eq!(r.capacidades, [Capacidad::Temas, Capacidad::Fondos]);
        assert_eq!(r.archivos.len(), p.archivos.len());
        assert!(sin_temporales(&base));

        // Otra vez con el mismo id y la misma versión: se rechaza y no se toca la instalada.
        let otra = analizar_bytes(&con("LICENSE", b"otra")).unwrap();
        assert!(matches!(
            instalar_en(&base, &otra, Origen::Archivo),
            Err(Problema::VersionNoNueva { instalada, nueva }) if instalada == "1.0.0" && nueva == "1.0.0"
        ));
        assert!(matches!(comprobar_en(&base, &otra), Err(Problema::VersionNoNueva { .. })));
        assert_eq!(fs::read(dir.join("LICENSE")).unwrap(), b"CC0");
        assert!(sin_temporales(&base));

        // Desactivar y volver a activar.
        fijar_activa_en(&base, "prueba", false).unwrap();
        assert_eq!(desactivadas_en(&base), ["prueba"]);
        fijar_activa_en(&base, "prueba", false).unwrap();
        assert_eq!(desactivadas_en(&base), ["prueba"]);

        desinstalar_en(&base, "prueba").unwrap();
        assert!(!dir.exists());
        assert!(desactivadas_en(&base).is_empty());
        assert!(sin_temporales(&base));
        assert!(matches!(desinstalar_en(&base, "prueba"), Err(Problema::NoInstalada(_))));
        fs::remove_dir_all(&base).unwrap();
    }

    /// Quitar nunca borra fuera de su carpeta: ni con un id que sea una ruta, ni con la carpeta
    /// de datos, ni siguiendo un enlace.
    #[test]
    fn quitar_solo_borra_su_carpeta() {
        let base = carpeta_temporal("quitar");
        let fuera = carpeta_temporal("quitar-fuera");
        fs::write(fuera.join("settings.ini"), "secreto=no tocar").unwrap();
        fs::write(base.join(ESTADO), "desactivadas = []").unwrap();
        for malo in ["", ".", "..", "../quitar-fuera", "a/b", "a\\b", "C:", "/", ESTADO, "Prueba"] {
            assert!(
                matches!(desinstalar_en(&base, malo), Err(Problema::NoInstalada(_))),
                "{malo}"
            );
        }
        assert!(base.join(ESTADO).is_file());
        // Un enlace con nombre de extensión que apunta afuera: no se sigue ni se borra lo de
        // afuera. (Crear enlaces en Windows puede necesitar permisos: si no se puede, se salta.)
        #[cfg(unix)]
        let enlace = std::os::unix::fs::symlink(&fuera, base.join("enlace")).is_ok();
        #[cfg(windows)]
        let enlace = std::os::windows::fs::symlink_dir(&fuera, base.join("enlace")).is_ok();
        if enlace {
            assert!(matches!(desinstalar_en(&base, "enlace"), Err(Problema::NoInstalada(_))));
            limpiar_restos(&base);
        }
        assert_eq!(fs::read_to_string(fuera.join("settings.ini")).unwrap(), "secreto=no tocar");
        let _ = fs::remove_dir_all(&base);
        fs::remove_dir_all(&fuera).unwrap();
    }

    /// Si algo falla a mitad de camino, no queda nada: ni la extensión ni la carpeta temporal.
    #[test]
    fn instalar_es_todo_o_nada() {
        let base = carpeta_temporal("atomica");
        let mut p = analizar_bytes(&zip_de(&archivos())).unwrap();
        // Una ruta que no pasaría el análisis (como si el paquete se hubiera armado a mano).
        p.archivos.push(crate::paquete::Archivo {
            ruta: "../settings.ini".into(),
            bytes: b"x".to_vec(),
        });
        assert!(matches!(
            instalar_en(&base, &p, Origen::Archivo),
            Err(Problema::RutaInsegura(_))
        ));
        assert!(fs::read_dir(&base).unwrap().next().is_none());
        assert!(!base.with_file_name("settings.ini").exists());
        // Un tema que se rompió después del análisis: al leerlo antes del cambio de nombre falla.
        let mut p = analizar_bytes(&zip_de(&archivos())).unwrap();
        for a in &mut p.archivos {
            if a.ruta == "temas/noche.toml" {
                a.bytes = b"formato = 1\nid = ".to_vec();
            }
        }
        assert!(matches!(instalar_en(&base, &p, Origen::Archivo), Err(Problema::Tema { .. })));
        assert!(fs::read_dir(&base).unwrap().next().is_none());
        // Restos de una instalación cortada: se limpian al cargar.
        fs::create_dir_all(base.join(".instalando-prueba-1-2/temas")).unwrap();
        fs::create_dir_all(base.join(".borrando-prueba-1-2")).unwrap();
        limpiar_restos(&base);
        assert!(fs::read_dir(&base).unwrap().next().is_none());
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn estado_tolera_basura() {
        let base = carpeta_temporal("estado");
        fs::write(base.join(ESTADO), "desactivadas = [\"ok\", \"../x\", 3, \"ok\"]").unwrap();
        assert_eq!(desactivadas_en(&base), ["ok"]);
        fs::write(base.join(ESTADO), "esto no es = = toml").unwrap();
        assert!(desactivadas_en(&base).is_empty());
        fijar_activa_en(&base, "otra", false).unwrap();
        assert_eq!(desactivadas_en(&base), ["otra"]);
        assert!(!base.join(format!("{ESTADO}.tmp")).exists());
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn limite_de_instaladas() {
        let base = carpeta_temporal("limite");
        for i in 0..MAX_INSTALADAS {
            fs::create_dir(base.join(format!("e{i}"))).unwrap();
        }
        let p = analizar_bytes(&zip_de(&archivos())).unwrap();
        assert!(matches!(comprobar_en(&base, &p), Err(Problema::DemasiadasInstaladas)));
        fs::remove_dir_all(&base).unwrap();
    }

    /// Actualizar: solo a una versión mayor, conserva los datos y el estado, borra la caché y
    /// dice qué capacidades son nuevas.
    #[test]
    fn actualizar_desde_un_archivo() {
        use crate::codigo::pruebas::vacio;
        let base = carpeta_temporal("actualizar");
        let v1 = analizar_bytes(&con_codigo("1.0.0", "\"eventos.sesion\"", &vacio())).unwrap();
        assert_eq!(comprobar_en(&base, &v1).unwrap(), Plan::Nueva);
        let dir = instalar_en(&base, &v1, Origen::Archivo).unwrap();
        // Lo que guardó la extensión y su código compilado.
        let datos = datos_en(&base, "codigo");
        fs::create_dir_all(&datos).unwrap();
        fs::write(datos.join("almacen.bin"), b"datos").unwrap();
        fs::create_dir_all(cache_en(&base)).unwrap();
        fs::write(cache_en(&base).join("codigo.abc.cwasm"), b"x").unwrap();
        fs::write(cache_en(&base).join("codigo-otra.abc.cwasm"), b"x").unwrap();
        fijar_activa_en(&base, "codigo", false).unwrap();

        // La misma versión o una menor: no.
        for v in ["1.0.0", "0.9.0"] {
            let p = analizar_bytes(&con_codigo(v, "\"eventos.sesion\"", &vacio())).unwrap();
            assert!(matches!(comprobar_en(&base, &p), Err(Problema::VersionNoNueva { .. })), "{v}");
        }
        // Una mayor que pide algo más.
        let v2 = analizar_bytes(&con_codigo("1.1.0", "\"eventos.sesion\", \"almacen\"", &vacio())).unwrap();
        let plan = comprobar_en(&base, &v2).unwrap();
        assert_eq!(
            plan,
            Plan::Actualizar {
                version: semver::Version::new(1, 0, 0),
                nuevas: vec![Capacidad::Almacen],
                autor: "Alguien".into()
            }
        );
        instalar_en(&base, &v2, Origen::Archivo).unwrap();
        let r = Registro::leer(&dir).unwrap();
        assert_eq!(r.version, "1.1.0");
        assert_eq!(r.capacidades, [Capacidad::EventosSesion, Capacidad::Almacen]);
        assert_eq!(fs::read(datos.join("almacen.bin")).unwrap(), b"datos");
        assert!(!cache_en(&base).join("codigo.abc.cwasm").exists());
        assert!(cache_en(&base).join("codigo-otra.abc.cwasm").exists());
        assert_eq!(desactivadas_en(&base), ["codigo"]);
        assert!(sin_temporales(&base));
        // Cargada sin problemas.
        let c = crate::registro::cargar_de(&base, false);
        assert!(matches!(c.extensiones[0].estado, crate::registro::Estado::Desactivada));

        // Quitar se lleva sus datos y su caché, no las de otra.
        fs::write(cache_en(&base).join("codigo.def.cwasm"), b"x").unwrap();
        desinstalar_en(&base, "codigo").unwrap();
        assert!(!datos.exists());
        assert!(!cache_en(&base).join("codigo.def.cwasm").exists());
        assert!(cache_en(&base).join("codigo-otra.abc.cwasm").exists());
        fs::remove_dir_all(&base).unwrap();
    }

    /// Una instalada dañada no se actualiza (hay que quitarla primero).
    #[test]
    fn no_actualiza_una_danada() {
        let base = carpeta_temporal("actualizar-danada");
        let p = analizar_bytes(&zip_de(&archivos())).unwrap();
        let dir = instalar_en(&base, &p, Origen::Archivo).unwrap();
        fs::remove_file(dir.join(REGISTRO)).unwrap();
        let m = MANIFIESTO.replace("version = \"1.0.0\"", "version = \"2.0.0\"");
        let v2 = analizar_bytes(&con("extension.toml", m.as_bytes())).unwrap();
        assert!(matches!(comprobar_en(&base, &v2), Err(Problema::YaInstalada(_))));
        fs::remove_dir_all(&base).unwrap();
    }
}
