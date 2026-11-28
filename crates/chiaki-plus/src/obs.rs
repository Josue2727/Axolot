// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Control de OBS (opcional): escena que captura la ventana de video de Axolot, arranque en la
//! bandeja grabando y/o con el búfer de clips, atajos y estado leído de su registro.
//!
//! No supone nada de la configuración de cada uno: usa el perfil y la colección de escenas que
//! OBS tenga activos (`[Basic]` de `user.ini` desde OBS 31, de `global.ini` antes), la carpeta,
//! el formato y el codificador de ese perfil, y crea su escena por obs-websocket si falta.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant, SystemTime};

use chiaki_i18n::t;
use serde_json::{json, Value as Json};

use crate::{obs_ws, proceso};

/// Escena que añadimos a la colección activa de OBS.
#[derive(Debug, Clone, Copy)]
pub struct Escena {
    pub nombre: &'static str,
    pub fuente: &'static str,
    /// Ventana a capturar: `título:clase:ejecutable`.
    pub ventana: &'static str,
}

/// La ventana de video de Axolot (`ChiakiGpuVideoSink`): solo el juego, sin la interfaz.
/// Los nombres son los de siempre: así se siguen usando las escenas que ya existen.
pub const ESCENA_CHIAKI: Escena = Escena {
    nombre: "06 PS5 chiaki",
    fuente: "PS5 - chiaki",
    ventana: "chiaki-gpu-video:ChiakiGpuVideoSink:axolot.exe",
};

/// El visor de la capturadora HDMI (`axolot --capturadora`).
pub const ESCENA_CAPTURADORA: Escena = Escena {
    nombre: "07 PS5 capturadora (chiaki)",
    fuente: "PS5 - capturadora (chiaki)",
    ventana: "PS5 por capturadora:ChiakiCaptura:axolot.exe",
};

/// Linux: `~/.config/obs-studio`, o la del OBS de Flatpak si solo existe esa.
#[cfg(not(windows))]
pub fn carpeta_obs() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let nativa = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".config"))
        .join("obs-studio");
    let flatpak = home.join(".var/app/com.obsproject.Studio/config/obs-studio");
    if !nativa.is_dir() && flatpak.is_dir() {
        flatpak
    } else {
        nativa
    }
}

#[cfg(windows)]
pub fn carpeta_obs() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join("obs-studio")
}

/// Linux: el paquete de la distro y el Flatpak (sistema o usuario). Si Axolot corre en Flatpak,
/// abrir el OBS de fuera pide `flatpak-spawn --host` (pendiente).
#[cfg(not(windows))]
fn candidatos() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = [
        "/usr/bin/obs",
        "/usr/local/bin/obs",
        "/var/lib/flatpak/exports/bin/com.obsproject.Studio",
    ]
    .into_iter()
    .map(PathBuf::from)
    .collect();
    if let Some(h) = std::env::var_os("HOME") {
        v.push(PathBuf::from(h).join(".local/share/flatpak/exports/bin/com.obsproject.Studio"));
    }
    v
}

/// Dónde puede estar `obs64.exe`: la carpeta que guarda el instalador oficial en el
/// registro, Archivos de programa y la versión de Steam.
#[cfg(windows)]
fn candidatos() -> Vec<PathBuf> {
    const EXE: &str = r"bin\64bit\obs64.exe";
    let mut v = Vec::new();
    for clave in [r"SOFTWARE\OBS Studio", r"SOFTWARE\WOW6432Node\OBS Studio"] {
        if let Ok(d) = windows_registry::LOCAL_MACHINE
            .open(clave)
            .and_then(|k| k.get_string(""))
        {
            v.push(PathBuf::from(d).join(EXE));
        }
    }
    for var in ["ProgramFiles", "ProgramW6432"] {
        if let Some(d) = std::env::var_os(var) {
            v.push(PathBuf::from(d).join("obs-studio").join(EXE));
        }
    }
    // Steam (app 1905180) en cualquier biblioteca, no solo la de Archivos de programa.
    if let Ok(d) = windows_registry::LOCAL_MACHINE
        .open(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Steam App 1905180")
        .and_then(|k| k.get_string("InstallLocation"))
    {
        v.push(PathBuf::from(d).join(EXE));
    }
    if let Some(d) = std::env::var_os("ProgramFiles(x86)") {
        v.push(
            PathBuf::from(d)
                .join(r"Steam\steamapps\common\OBS Studio")
                .join(EXE),
        );
    }
    v
}

pub fn exe() -> Option<PathBuf> {
    candidatos().into_iter().find(|p| p.is_file())
}

/// ¿Está OBS Studio instalado? Sin él no se ofrece grabar, ni los clips, ni el directo.
pub fn instalado() -> bool {
    exe().is_some()
}

pub fn corriendo() -> bool {
    proceso::corriendo("obs64.exe")
}

// ------------------------------------------------------------------ perfil y colección activos

/// Perfil y colección de escenas que OBS tiene activos (sección `[Basic]`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Activos {
    /// `Profile`: el nombre del perfil.
    pub perfil: Option<String>,
    /// `ProfileDir`: su carpeta en `basic/profiles`.
    pub perfil_dir: Option<String>,
    /// `SceneCollection`: el nombre de la colección.
    pub coleccion: Option<String>,
    /// `SceneCollectionFile`: su archivo en `basic/scenes` (sin `.json`).
    pub coleccion_archivo: Option<String>,
}

/// Lee `[Basic]` de `user.ini` (OBS 31 o más nuevo) o, si no existe, de `global.ini` (antes).
/// Al pasar a OBS 31, `global.ini` se queda con valores viejos: con `user.ini` no se mira.
pub fn activos_de(user_ini: Option<&str>, global_ini: Option<&str>) -> Activos {
    let Some(t) = user_ini.or(global_ini) else {
        return Activos::default();
    };
    let valor = |k: &str| {
        ini(t, "Basic", k)
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    };
    Activos {
        perfil: valor("Profile"),
        perfil_dir: valor("ProfileDir"),
        coleccion: valor("SceneCollection"),
        coleccion_archivo: valor("SceneCollectionFile"),
    }
}

pub fn activos() -> Activos {
    let base = carpeta_obs();
    let leer = |n: &str| std::fs::read_to_string(base.join(n)).ok();
    activos_de(leer("user.ini").as_deref(), leer("global.ini").as_deref())
}

/// Archivos de `carpeta` (no recursivo) que cumplen `f`.
fn archivos(carpeta: &Path, f: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(carpeta)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && f(p))
        .collect();
    v.sort();
    v
}

/// `basic.ini` del perfil activo dentro de la carpeta de OBS `base`: el de `ProfileDir`; si no
/// está, el perfil que se llama `Profile`; si OBS solo tiene un perfil, ese.
pub fn ruta_perfil_en(base: &Path, a: &Activos) -> Option<PathBuf> {
    let perfiles = base.join("basic").join("profiles");
    if let Some(d) = &a.perfil_dir {
        let r = perfiles.join(d).join("basic.ini");
        if r.is_file() {
            return Some(r);
        }
    }
    let todos: Vec<PathBuf> = std::fs::read_dir(&perfiles)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join("basic.ini"))
        .filter(|r| r.is_file())
        .collect();
    if let Some(n) = &a.perfil {
        let nombre = |r: &PathBuf| {
            std::fs::read_to_string(r)
                .ok()
                .and_then(|t| ini(&t, "General", "Name"))
        };
        if let Some(r) = todos
            .iter()
            .find(|r| nombre(r).as_deref() == Some(n.as_str()))
        {
            return Some(r.clone());
        }
    }
    (todos.len() == 1).then(|| todos[0].clone())
}

/// Colección de escenas activa dentro de la carpeta de OBS `base`: la de
/// `SceneCollectionFile`; si no está, la que se llama `SceneCollection`; si solo hay una, esa.
pub fn ruta_coleccion_en(base: &Path, a: &Activos) -> Option<PathBuf> {
    let escenas = base.join("basic").join("scenes");
    if let Some(f) = &a.coleccion_archivo {
        let r = escenas.join(format!("{f}.json"));
        if r.is_file() {
            return Some(r);
        }
    }
    let es_json = |p: &Path| {
        p.extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("json"))
    };
    let todas = archivos(&escenas, es_json);
    if let Some(n) = &a.coleccion {
        let nombre = |r: &PathBuf| {
            std::fs::read_to_string(r)
                .ok()
                .and_then(|t| serde_json::from_str::<Json>(&t).ok())
                .and_then(|j| j.get("name").and_then(Json::as_str).map(str::to_owned))
        };
        if let Some(r) = todas
            .iter()
            .find(|r| nombre(r).as_deref() == Some(n.as_str()))
        {
            return Some(r.clone());
        }
    }
    (todas.len() == 1).then(|| todas[0].clone())
}

fn ruta_coleccion() -> Option<PathBuf> {
    ruta_coleccion_en(&carpeta_obs(), &activos())
}

fn coleccion() -> Option<Json> {
    let t = std::fs::read_to_string(ruta_coleccion()?).ok()?;
    serde_json::from_str(&t).ok()
}

// ------------------------------------------------------------------ escena (JSON puro)

fn fuente<'a>(j: &'a Json, nombre: &str) -> Option<&'a Json> {
    j.get("sources")?
        .as_array()?
        .iter()
        .find(|s| s.get("name").and_then(Json::as_str) == Some(nombre))
}

pub fn tiene_escena(j: &Json, e: &Escena) -> bool {
    fuente(j, e.nombre).is_some()
}

/// Ejecutable de antes del cambio de nombre: las escenas instaladas entonces capturan su
/// ventana y OBS (prioridad «ejecutable») no encontraría la de `axolot.exe`.
const EXE_ANTERIOR: &str = ":chiaki.exe";

/// ¿La captura de la escena apunta a una ventana vieja que hay que poner al día?
fn ventana_vieja(ventana: &str, e: &Escena) -> bool {
    ventana != e.ventana && ventana.ends_with(EXE_ANTERIOR)
}

/// Pone al día la ventana de la captura de `e` en la colección; true si cambió algo.
pub fn ventana_al_dia(j: &mut Json, e: &Escena) -> bool {
    let Some(lista) = j.get_mut("sources").and_then(Json::as_array_mut) else {
        return false;
    };
    let mut cambio = false;
    for f in lista
        .iter_mut()
        .filter(|f| f.get("name").and_then(Json::as_str) == Some(e.fuente))
    {
        let vieja = f["settings"]["window"]
            .as_str()
            .is_some_and(|w| ventana_vieja(w, e));
        if vieja {
            f["settings"]["window"] = json!(e.ventana);
            cambio = true;
        }
    }
    cambio
}

/// Lo mismo con OBS abierto, por obs-websocket (OBS lo guarda en la colección).
pub fn ventana_al_dia_en_vivo(e: &Escena) {
    let r = obs_ws::con(|o| {
        let s = o.pedir("GetInputSettings", Some(json!({ "inputName": e.fuente })))?;
        let vieja = s["inputSettings"]["window"]
            .as_str()
            .is_some_and(|w| ventana_vieja(w, e));
        if vieja {
            o.pedir(
                "SetInputSettings",
                Some(json!({
                    "inputName": e.fuente,
                    "inputSettings": { "window": e.ventana },
                    "overlay": true,
                })),
            )?;
        }
        Ok(vieja)
    });
    if let Ok(true) = r {
        tracing::info!("plus: capture source '{}' updated to {}", e.fuente, e.ventana);
    }
}

/// Tipo de fuente de OBS que captura la ventana de video de Axolot: la captura de juego en modo
/// ventana (engancha el renderizado y trae su audio). Solo existe en Windows.
#[cfg(windows)]
const CAPTURA: Option<&str> = Some("game_capture");
#[cfg(not(windows))]
const CAPTURA: Option<&str> = None;

/// Ajustes de la captura de juego de la escena `e` (los de `game_capture` de OBS).
pub fn ajustes_captura(e: &Escena) -> Json {
    json!({
        "capture_mode": "window",
        "window": e.ventana,
        // 2 = ventana del mismo ejecutable si cambia el título.
        "priority": 2,
        "capture_audio": true,
        "capture_cursor": false,
        "limit_framerate": true,
        "capture_overlays": false,
        "anti_cheat_hook": true,
    })
}

/// ¿Está la escena en la lista de `GetSceneList`?
pub fn escena_en_lista(lista: &Json, nombre: &str) -> bool {
    lista
        .get("scenes")
        .and_then(Json::as_array)
        .is_some_and(|v| {
            v.iter()
                .any(|s| s.get("sceneName").and_then(Json::as_str) == Some(nombre))
        })
}

/// Crea la escena `e` por obs-websocket si la colección abierta no la tiene: una captura de
/// `tipo` de la ventana de Axolot que llena el lienzo sin deformarse. `Ok(true)` si la creó.
pub fn crear_escena(o: &mut obs_ws::Obs, e: &Escena, tipo: &str) -> Result<bool, obs_ws::Fallo> {
    if escena_en_lista(&o.pedir("GetSceneList", None)?, e.nombre) {
        return Ok(false);
    }
    o.pedir("CreateScene", Some(json!({ "sceneName": e.nombre })))?;
    let nueva = o.pedir(
        "CreateInput",
        Some(json!({
            "sceneName": e.nombre,
            "inputName": e.fuente,
            "inputKind": tipo,
            "inputSettings": ajustes_captura(e),
        })),
    );
    let item = match nueva {
        Ok(r) => r,
        // La fuente ya existe (la usa otra escena): se pone la misma.
        Err(f) if f.codigo == Some(obs_ws::YA_EXISTE) => o.pedir(
            "CreateSceneItem",
            Some(json!({ "sceneName": e.nombre, "sourceName": e.fuente })),
        )?,
        Err(f) => return Err(f),
    };
    let video = o.pedir("GetVideoSettings", None)?;
    let medida = |k: &str| video.get(k).and_then(Json::as_f64).filter(|v| *v >= 1.0);
    if let (Some(id), Some(ancho), Some(alto)) = (
        item.get("sceneItemId").and_then(Json::as_i64),
        medida("baseWidth"),
        medida("baseHeight"),
    ) {
        // Arriba a la izquierda (5) y escalada dentro del lienzo entero, centrada (0).
        let t = json!({
            "positionX": 0.0,
            "positionY": 0.0,
            "alignment": 5,
            "boundsType": "OBS_BOUNDS_SCALE_INNER",
            "boundsAlignment": 0,
            "boundsWidth": ancho,
            "boundsHeight": alto,
        });
        let r = o.pedir(
            "SetSceneItemTransform",
            Some(json!({ "sceneName": e.nombre, "sceneItemId": id, "sceneItemTransform": t })),
        );
        if let Err(f) = r {
            tracing::warn!("plus: could not fit the capture to the OBS canvas: {f}");
        }
    }
    Ok(true)
}

/// Con OBS abierto: crea la escena de Axolot en la colección activa si falta. `Ok(true)` si la
/// creó; `Ok(false)` si ya estaba (o en este sistema no hay captura de juego).
pub fn asegurar_escena_en_vivo(e: &Escena) -> Result<bool, obs_ws::Fallo> {
    let Some(tipo) = CAPTURA else {
        return Ok(false);
    };
    let r = obs_ws::con(|o| crear_escena(o, e, tipo));
    if let Ok(true) = r {
        tracing::info!(
            "plus: scene '{}' added to the active OBS scene collection",
            e.nombre
        );
    }
    r
}

/// ¿La colección activa ya tiene la escena? (leído del archivo, con OBS cerrado o abierto).
pub fn escena_en_coleccion(e: &Escena) -> bool {
    coleccion().is_some_and(|j| tiene_escena(&j, e))
}

/// Atajo para elegir la escena puesto en OBS (`hotkeys` de la escena en la colección).
pub fn atajo_de_escena(j: &Json, e: &Escena) -> Option<Atajo> {
    let b = fuente(j, e.nombre)?
        .get("hotkeys")?
        .get("OBSBasic.SelectScene")?
        .as_array()?
        .first()?;
    atajo_de_json(b)
}

/// Pone al día en la colección activa la captura de una escena hecha cuando el ejecutable se
/// llamaba `chiaki.exe` (solo con OBS cerrado: al salir reescribe la colección). Respalda la
/// colección en `OBS-chiaki-<fecha>` junto a ella. Devuelve el respaldo si cambió algo.
pub fn poner_al_dia(e: &Escena) -> Result<Option<PathBuf>, String> {
    if corriendo() {
        return Err("OBS is running: can't modify the scene collection".into());
    }
    let Some(ruta) = ruta_coleccion() else {
        return Ok(None);
    };
    let texto =
        std::fs::read_to_string(&ruta).map_err(|err| format!("{}: {err}", ruta.display()))?;
    let mut j: Json = serde_json::from_str(&texto).map_err(|err| err.to_string())?;
    if !ventana_al_dia(&mut j, e) {
        return Ok(None);
    }
    let base = ruta.parent().unwrap_or(Path::new(".")).to_path_buf();
    let respaldo = base.join(format!("OBS-chiaki-{}", marca_tiempo()));
    std::fs::create_dir_all(&respaldo).map_err(|err| err.to_string())?;
    let archivo = ruta.file_name().unwrap_or_default();
    std::fs::write(respaldo.join(archivo), &texto).map_err(|err| err.to_string())?;
    let nuevo = serde_json::to_string_pretty(&j).map_err(|err| err.to_string())?;
    std::fs::write(&ruta, nuevo).map_err(|err| err.to_string())?;
    Ok(Some(respaldo))
}

fn marca_tiempo() -> String {
    let s = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    s.to_string()
}

// ------------------------------------------------------------------ perfil (ini)

/// Valor `clave` de la sección `[seccion]` de un .ini de OBS.
pub fn ini(texto: &str, seccion: &str, clave: &str) -> Option<String> {
    let mut dentro = false;
    for l in texto.lines() {
        // OBS guarda los .ini con BOM: sin quitarlo, la primera sección no se reconoce.
        let l = l.trim().trim_start_matches('\u{feff}');
        if l.starts_with('[') {
            dentro = l == format!("[{seccion}]");
        } else if dentro {
            if let Some((k, v)) = l.split_once('=') {
                if k == clave {
                    return Some(v.to_owned());
                }
            }
        }
    }
    None
}

/// Atajo de teclado de OBS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Atajo {
    pub vk: u16,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

pub fn vk_de_obs(k: &str) -> Option<u16> {
    let r = k.strip_prefix("OBS_KEY_")?;
    if let Some(n) = r.strip_prefix('F').and_then(|n| n.parse::<u16>().ok()) {
        if (1..=24).contains(&n) {
            return Some(0x70 + n - 1);
        }
    }
    let mut c = r.chars();
    match (c.next(), c.next()) {
        (Some(ch), None) if ch.is_ascii_uppercase() || ch.is_ascii_digit() => Some(ch as u16),
        _ => None,
    }
}

/// Primer atajo de `{"bindings":[{"key":"OBS_KEY_F11","control":true,...}]}`.
pub fn atajo(valor: &str) -> Option<Atajo> {
    let j: Json = serde_json::from_str(valor).ok()?;
    atajo_de_json(j.get("bindings")?.as_array()?.first()?)
}

/// Un atajo de OBS en JSON: `{"key":"OBS_KEY_F11","control":true,...}`.
fn atajo_de_json(b: &Json) -> Option<Atajo> {
    let si = |k: &str| b.get(k).and_then(Json::as_bool).unwrap_or(false);
    Some(Atajo {
        vk: vk_de_obs(b.get("key")?.as_str()?)?,
        ctrl: si("control"),
        shift: si("shift"),
        alt: si("alt"),
    })
}

/// Prefijo de fábrica de los clips de OBS (`RecRBPrefix`).
pub const PREFIJO_CLIPS: &str = "Replay";
/// Segundos de fábrica del búfer de repetición de OBS (`RecRBTime`).
pub const BUFER_DE_FABRICA: u32 = 20;

#[derive(Debug, Clone, Default)]
pub struct Perfil {
    pub nombre: String,
    pub iniciar_grabacion: Option<Atajo>,
    pub detener_grabacion: Option<Atajo>,
    pub iniciar_bufer: Option<Atajo>,
    pub detener_bufer: Option<Atajo>,
    pub guardar_clip: Option<Atajo>,
    pub reanudar_grabacion: Option<Atajo>,
    pub iniciar_directo: Option<Atajo>,
    pub detener_directo: Option<Atajo>,
    /// Carpeta de grabación (`None` = la de fábrica de OBS, que [`perfil`] rellena).
    pub carpeta: Option<PathBuf>,
    pub segundos_bufer: Option<u32>,
    /// ¿Está encendido el búfer de repetición en el perfil (`RecRB`)?
    pub bufer: bool,
    /// Con qué empieza el nombre de los clips (`RecRBPrefix`, «Replay» de fábrica).
    pub prefijo_clips: String,
    /// `false` si el perfil no admite búfer de repetición (salida FFmpeg personalizada en modo
    /// avanzado, o calidad «Sin pérdida» en el sencillo).
    pub bufer_posible: bool,
}

pub fn perfil_de(t: &str) -> Perfil {
    let avanzado = ini(t, "Output", "Mode").as_deref() == Some("Advanced");
    let sal = if avanzado { "AdvOut" } else { "SimpleOutput" };
    let igual =
        |s: &str, k: &str, v: &str| ini(t, s, k).is_some_and(|x| x.trim().eq_ignore_ascii_case(v));
    // Modo avanzado con «Salida FFmpeg personalizada»: graba en `FFFilePath` y sin búfer.
    let ffmpeg = avanzado && igual("AdvOut", "RecType", "FFmpeg");
    let sin_perdida = !avanzado && igual("SimpleOutput", "RecQuality", "Lossless");
    let clave_carpeta = match (avanzado, ffmpeg) {
        (false, _) => "FilePath",
        (true, false) => "RecFilePath",
        (true, true) => "FFFilePath",
    };
    let a = |n: &str| ini(t, "Hotkeys", n).and_then(|v| atajo(&v));
    Perfil {
        nombre: ini(t, "General", "Name").unwrap_or_default(),
        iniciar_grabacion: a("OBSBasic.StartRecording"),
        detener_grabacion: a("OBSBasic.StopRecording"),
        iniciar_bufer: a("OBSBasic.StartReplayBuffer"),
        detener_bufer: a("OBSBasic.StopReplayBuffer"),
        guardar_clip: a("OBSBasic.SaveReplayBuffer"),
        reanudar_grabacion: a("OBSBasic.UnpauseRecording"),
        iniciar_directo: a("OBSBasic.StartStreaming"),
        detener_directo: a("OBSBasic.StopStreaming"),
        carpeta: ini(t, sal, clave_carpeta)
            .or_else(|| ini(t, sal, "RecFilePath"))
            .or_else(|| ini(t, sal, "FilePath"))
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
            .map(ruta_de_obs),
        segundos_bufer: Some(
            ini(t, sal, "RecRBTime")
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(BUFER_DE_FABRICA),
        ),
        bufer: igual(sal, "RecRB", "true"),
        // OBS lo lee de `SimpleOutput` también en modo avanzado.
        prefijo_clips: ini(t, "SimpleOutput", "RecRBPrefix")
            .unwrap_or_else(|| PREFIJO_CLIPS.to_owned()),
        bufer_posible: !ffmpeg && !sin_perdida,
    }
}

/// OBS guarda las rutas con `/`; en Windows se pasan a `\`.
#[cfg(windows)]
pub(crate) fn ruta_de_obs(p: String) -> PathBuf {
    PathBuf::from(p.replace('/', r"\"))
}

#[cfg(not(windows))]
pub(crate) fn ruta_de_obs(p: String) -> PathBuf {
    PathBuf::from(p)
}

fn ruta_perfil() -> Option<PathBuf> {
    ruta_perfil_en(&carpeta_obs(), &activos())
}

/// El perfil activo de OBS (`None` si OBS no tiene ninguno, p. ej. si nunca se abrió). Sin
/// carpeta puesta, la de fábrica de OBS: la carpeta Videos del usuario.
pub fn perfil() -> Option<Perfil> {
    let t = std::fs::read_to_string(ruta_perfil()?).ok()?;
    let mut p = perfil_de(&t);
    if p.carpeta.is_none() {
        p.carpeta = Some(crate::carpetas::videos_del_usuario());
    }
    Some(p)
}

/// La carpeta de grabación del perfil activo, para mostrarla en los ajustes: la interfaz la
/// pide en cada cuadro, así que se vuelve a leer de los archivos de OBS como mucho cada 2 s.
pub fn carpeta_para_mostrar() -> Option<PathBuf> {
    static CACHE: std::sync::Mutex<Option<(Instant, Option<PathBuf>)>> =
        std::sync::Mutex::new(None);
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    match &*c {
        Some((cuando, carpeta)) if cuando.elapsed() < Duration::from_secs(2) => carpeta.clone(),
        _ => {
            let carpeta = perfil().and_then(|p| p.carpeta);
            *c = Some((Instant::now(), carpeta.clone()));
            carpeta
        }
    }
}

/// `texto` con `clave=valor` en `[seccion]`: cambia la línea si ya está, si no la añade al
/// final de la sección (o la sección al final). Respeta BOM, saltos de línea y el resto.
pub fn fijar_ini(texto: &str, seccion: &str, clave: &str, valor: &str) -> String {
    let (bom, cuerpo) = match texto.strip_prefix('\u{feff}') {
        Some(r) => ("\u{feff}", r),
        None => ("", texto),
    };
    let nl = if cuerpo.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut lineas: Vec<String> = cuerpo.lines().map(str::to_owned).collect();
    let nueva = format!("{clave}={valor}");
    let cabecera = format!("[{seccion}]");
    match lineas.iter().position(|l| l.trim() == cabecera) {
        Some(ini) => {
            let fin = lineas[ini + 1..]
                .iter()
                .position(|l| l.trim().starts_with('['))
                .map_or(lineas.len(), |i| ini + 1 + i);
            let existente = (ini + 1..fin).find(|&i| {
                lineas[i]
                    .trim()
                    .split_once('=')
                    .is_some_and(|(k, _)| k == clave)
            });
            match existente {
                Some(i) => lineas[i] = nueva,
                None => {
                    // Tras la última línea con algo de la sección (las vacías separan).
                    let ultima = (ini..fin)
                        .rev()
                        .find(|&i| !lineas[i].trim().is_empty())
                        .unwrap_or(ini);
                    lineas.insert(ultima + 1, nueva);
                }
            }
        }
        None => {
            if lineas.last().is_some_and(|l| !l.trim().is_empty()) {
                lineas.push(String::new());
            }
            lineas.push(cabecera);
            lineas.push(nueva);
        }
    }
    let mut t = lineas.join(nl);
    if cuerpo.is_empty() || cuerpo.ends_with('\n') {
        t.push_str(nl);
    }
    format!("{bom}{t}")
}

/// Perfil con el búfer de repetición encendido (OBS lo trae apagado), de al menos `segundos` y
/// `mb` de memoria.
pub fn con_bufer(t: &str, segundos: u32, mb: u32) -> String {
    let avanzado = ini(t, "Output", "Mode").as_deref() == Some("Advanced");
    let sal = if avanzado { "AdvOut" } else { "SimpleOutput" };
    let actual = |t: &str, k: &str| -> u32 {
        ini(t, sal, k)
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0)
    };
    let mut t = t.to_owned();
    if !perfil_de(&t).bufer {
        t = fijar_ini(&t, sal, "RecRB", "true");
    }
    if actual(&t, "RecRBTime") < segundos {
        t = fijar_ini(&t, sal, "RecRBTime", &segundos.to_string());
    }
    if actual(&t, "RecRBSize") < mb {
        t = fijar_ini(&t, sal, "RecRBSize", &mb.to_string());
    }
    t
}

/// Enciende y amplía el búfer de repetición del perfil activo (solo con OBS cerrado: al salir
/// reescribe el perfil). La primera vez guarda `basic.ini.antes-de-chiaki`. `true` = cambiado.
pub fn asegurar_bufer(segundos: u32, mb: u32) -> Result<bool, String> {
    if corriendo() {
        return Err(
            "OBS is running: the buffer will be enlarged the next time chiaki opens it".into(),
        );
    }
    let ruta = ruta_perfil().ok_or("OBS has no profile yet (open OBS once)")?;
    let previo = std::fs::read_to_string(&ruta).map_err(|e| format!("{}: {e}", ruta.display()))?;
    if !perfil_de(&previo).bufer_posible {
        return Err(
            "the OBS profile can't use the replay buffer (custom FFmpeg output or lossless quality)"
                .into(),
        );
    }
    let nuevo = con_bufer(&previo, segundos, mb);
    if nuevo == previo {
        return Ok(false);
    }
    guardar_perfil(&ruta, &previo, &nuevo)?;
    Ok(true)
}

/// Escribe el perfil nuevo; la primera vez guarda el de antes en `basic.ini.antes-de-chiaki`.
fn guardar_perfil(ruta: &Path, previo: &str, nuevo: &str) -> Result<(), String> {
    let copia = ruta.with_extension("ini.antes-de-chiaki");
    if !copia.exists() {
        std::fs::write(&copia, previo).map_err(|e| format!("{}: {e}", copia.display()))?;
    }
    std::fs::write(ruta, nuevo).map_err(|e| format!("{}: {e}", ruta.display()))
}

// ------------------------------------------------------------------ directo

/// Tasa del directo que chiaki pone en OBS: la que admiten Twitch, YouTube, Kick y TikTok.
pub const KBPS_DIRECTO: u32 = 6000;

/// Codificador H.264 por GPU para el directo, del mismo fabricante que el de la grabación
/// (`av1_texture_amf`, `jim_av1_nvenc`, `obs_qsv11_av1`… o en modo sencillo `amd_av1`,
/// `nvenc`, `qsv`…). H.264 porque es lo único que aceptan todas las plataformas. `None` si la
/// grabación no va por GPU.
pub fn h264_de_gpu(grabacion: &str, avanzado: bool) -> Option<&'static str> {
    let g = grabacion.to_ascii_lowercase();
    let fabricante = if g.contains("amf") || g.starts_with("amd") {
        0
    } else if g.contains("nvenc") {
        1
    } else if g.contains("qsv") {
        2
    } else {
        return None;
    };
    Some(match (avanzado, fabricante) {
        (true, 0) => "h264_texture_amf",
        (true, 1) if g.starts_with("jim_") => "jim_nvenc",
        (true, 1) => "obs_nvenc_h264_tex",
        (true, _) => "obs_qsv11_v2",
        (false, 0) => "amd",
        (false, 1) => "nvenc",
        (false, _) => "qsv",
    })
}

/// Perfil con el directo por GPU si iba por CPU (x264, lo de fábrica de OBS), con el mismo
/// fabricante que la grabación. Devuelve el perfil y el codificador puesto (`None` = igual).
pub fn con_directo_por_gpu(t: &str) -> (String, Option<&'static str>) {
    let avanzado = ini(t, "Output", "Mode").as_deref() == Some("Advanced");
    let (sal, clave, x264) = if avanzado {
        ("AdvOut", "Encoder", "obs_x264")
    } else {
        ("SimpleOutput", "StreamEncoder", "x264")
    };
    if ini(t, sal, clave).is_some_and(|v| v.trim() != x264) {
        return (t.to_owned(), None);
    }
    match ini(t, sal, "RecEncoder").and_then(|g| h264_de_gpu(g.trim(), avanzado)) {
        Some(gpu) => (fijar_ini(t, sal, clave, gpu), Some(gpu)),
        None => (t.to_owned(), None),
    }
}

/// Ajustes del codificador del directo (`streamEncoder.json`): tasa constante, clave cada 2 s.
pub fn ajustes_directo(codificador: &str) -> Json {
    let mut j = json!({"rate_control": "CBR", "bitrate": KBPS_DIRECTO, "keyint_sec": 2});
    if codificador.contains("amf") {
        j["preset"] = "quality".into();
        j["profile"] = "high".into();
    }
    j
}

/// Pone el directo por GPU en el perfil (solo con OBS cerrado; si ya está, nada). Con el
/// x264 de fábrica, un directo a 1080p60 se come el procesador. Devuelve el codificador puesto.
pub fn asegurar_directo_por_gpu() -> Result<Option<&'static str>, String> {
    if corriendo() {
        return Ok(None);
    }
    let Some(ruta) = ruta_perfil() else {
        return Ok(None);
    };
    let previo = std::fs::read_to_string(&ruta).map_err(|e| format!("{}: {e}", ruta.display()))?;
    let (nuevo, puesto) = con_directo_por_gpu(&previo);
    let Some(c) = puesto else {
        return Ok(None);
    };
    guardar_perfil(&ruta, &previo, &nuevo)?;
    let json = ruta.with_file_name("streamEncoder.json");
    if ini(&nuevo, "Output", "Mode").as_deref() == Some("Advanced") && !json.exists() {
        let texto = serde_json::to_string_pretty(&ajustes_directo(c)).unwrap_or_default();
        std::fs::write(&json, texto).map_err(|e| format!("{}: {e}", json.display()))?;
    }
    Ok(Some(c))
}

/// Estado del directo según OBS (`GetStreamStatus`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Directo {
    pub activo: bool,
    pub reconectando: bool,
    pub duracion: Duration,
    /// Fotogramas que no salieron (red o codificador saturados) y total enviados.
    pub saltados: u64,
    pub total: u64,
}

pub fn directo_de(j: &Json) -> Directo {
    let n = |k: &str| j.get(k).and_then(Json::as_u64).unwrap_or(0);
    let b = |k: &str| j.get(k).and_then(Json::as_bool).unwrap_or(false);
    Directo {
        activo: b("outputActive"),
        reconectando: b("outputReconnecting"),
        duracion: Duration::from_millis(n("outputDuration")),
        saltados: n("outputSkippedFrames"),
        total: n("outputTotalFrames"),
    }
}

/// Estado del directo (solo con obs-websocket). `None` si OBS no está o no responde.
pub fn directo() -> Option<Directo> {
    if !corriendo() {
        return None;
    }
    obs_ws::con(|o| o.pedir("GetStreamStatus", None))
        .ok()
        .map(|j| directo_de(&j))
}

/// Plataforma puesta en OBS › Ajustes › Emisión («Twitch», «YouTube - RTMPS», «Kick»…).
/// `None` si falta la clave de retransmisión. La clave no sale de aquí ni va al log.
pub fn plataforma_de(j: &Json) -> Option<String> {
    let tipo = j
        .get("streamServiceType")
        .and_then(Json::as_str)
        .unwrap_or_default();
    let s = j
        .get("streamServiceSettings")
        .cloned()
        .unwrap_or(Json::Null);
    let texto = |k: &str| {
        s.get(k)
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty())
    };
    let lista = match tipo {
        "rtmp_common" => texto("key").is_some(),
        "rtmp_custom" => texto("key").is_some() && texto("server").is_some(),
        "whip_custom" => texto("server").is_some(),
        _ => false,
    };
    if !lista {
        return None;
    }
    if tipo == "rtmp_common" {
        return Some(
            texto("service")
                .unwrap_or(t!("plus.obs.your_platform"))
                .to_owned(),
        );
    }
    let srv = texto("server").unwrap_or_default().to_ascii_lowercase();
    let nombre = [
        ("kick", "Kick"),
        ("tiktok", "TikTok"),
        ("twitch", "Twitch"),
        ("youtube", "YouTube"),
    ]
    .into_iter()
    .find(|(k, _)| srv.contains(k))
    .map_or(t!("plus.obs.your_server"), |(_, n)| n);
    Some(nombre.to_owned())
}

/// Plataforma del directo configurada en OBS (ver [`plataforma_de`]).
pub fn plataforma() -> Result<Option<String>, String> {
    obs_ws::con(|o| o.pedir("GetStreamServiceSettings", None))
        .map(|j| plataforma_de(&j))
        .map_err(|e| e.texto)
}

// ------------------------------------------------------------------ estado

/// Salidas de OBS en marcha según su registro.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Salidas {
    pub grabando: bool,
    pub bufer: bool,
    pub transmitiendo: bool,
    pub camara: bool,
}

impl Salidas {
    /// Algo que no conviene cortar al cerrar OBS (aparte de lo que abrimos nosotros).
    pub fn ajenas(&self) -> bool {
        self.transmitiendo || self.camara
    }
}

fn activa(log: &str, clave: &str) -> bool {
    let ini = log.rfind(&format!("==== {clave} Start"));
    let fin = log.rfind(&format!("==== {clave} Stop"));
    match (ini, fin) {
        (Some(i), Some(f)) => i > f,
        (Some(_), None) => true,
        _ => false,
    }
}

pub fn salidas_de(log: &str) -> Salidas {
    Salidas {
        grabando: activa(log, "Recording"),
        bufer: activa(log, "Replay Buffer"),
        transmitiendo: activa(log, "Streaming"),
        camara: activa(log, "Virtual Camera"),
    }
}

/// ¿La grabación quedó en pausa según el registro? (la última pausa va después de la última
/// reanudación, inicio o fin de grabación).
pub fn en_pausa_de(log: &str) -> bool {
    let ultima = |m: &str| log.rfind(m);
    let pausa = ultima("Pausing recording");
    let despues = [
        ultima("Unpausing recording"),
        ultima("==== Recording Start"),
        ultima("==== Recording Stop"),
    ]
    .into_iter()
    .flatten()
    .max();
    match (pausa, despues) {
        (Some(p), Some(d)) => p > d,
        (Some(_), None) => true,
        _ => false,
    }
}

/// Si la grabación está en pausa (p. ej. un Ctrl+Shift+F9 sin querer), la reanuda: mientras
/// está en pausa no se graba nada y OBS tampoco guarda clips. Devuelve si estaba en pausa.
pub fn reanudar_si_en_pausa(perfil: Option<&Perfil>) -> bool {
    if !corriendo() {
        return false;
    }
    let ws = obs_ws::con(|o| {
        let r = o.pedir("GetRecordStatus", None)?;
        let pausa = r.get("outputPaused").and_then(Json::as_bool) == Some(true);
        if pausa {
            o.pedir("ResumeRecord", None)?;
        }
        Ok(pausa)
    });
    let pausa = match ws {
        Ok(p) => p,
        Err(e) if e.codigo.is_some() => {
            tracing::warn!("plus: could not resume the recording: {e}");
            true
        }
        Err(_) => {
            if !en_pausa_de(&registro()) {
                return false;
            }
            match perfil.and_then(|p| p.reanudar_grabacion) {
                Some(a) => {
                    pulsar(a);
                }
                None => tracing::warn!("plus: OBS has no shortcut to resume the recording"),
            }
            true
        }
    };
    if pausa {
        tracing::warn!("plus: OBS recording was paused: resuming it");
    }
    pausa
}

/// Texto del registro más reciente de OBS.
pub fn registro() -> String {
    std::fs::read_dir(carpeta_obs().join("logs"))
        .ok()
        .and_then(|d| {
            d.flatten()
                .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
                .max_by_key(|(t, _)| *t)
        })
        .and_then(|(_, p)| std::fs::read(p).ok())
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default()
}

/// Ruta entre comillas que sigue a `marca` en una línea del registro de OBS
/// (`… Writing file 'E:/Videos/a b.mp4'...`): hasta la última comilla de la línea, así que sirve
/// aunque la ruta lleve un apóstrofo.
pub(crate) fn ruta_en_linea(linea: &str, marca: &str) -> Option<PathBuf> {
    let i = linea.find(marca)? + marca.len();
    let resto = linea[i..].trim_end();
    let fin = resto.rfind('\'')?;
    let ruta = &resto[..fin];
    (!ruta.is_empty()).then(|| ruta_de_obs(ruta.to_owned()))
}

/// Archivo de la última grabación según el registro de OBS: el primero que escribió desde el
/// fin de la grabación anterior (`Writing file '…'...` del muxer de FFmpeg o
/// `Writing Hybrid MP4/MOV file '…'...`). Esos textos no se traducen: valen en cualquier
/// idioma de OBS, con cualquier formato de nombre y contenedor. El búfer de repetición no los
/// escribe (avisa con `Wrote replay buffer to`).
pub fn grabacion_del_registro(log: &str) -> Option<PathBuf> {
    let inicio = log.rfind("==== Recording Start")?;
    let desde = log[..inicio].rfind("==== Recording Stop").unwrap_or(0);
    log[desde..].lines().find_map(|l| {
        ruta_en_linea(l, "Writing file '")
            .or_else(|| ruta_en_linea(l, "Writing Hybrid MP4/MOV file '"))
    })
}

/// Estado actual: preguntado a OBS por obs-websocket o, si no está, leído de su registro.
/// Sin OBS abierto, todo apagado.
pub fn salidas() -> Salidas {
    if !corriendo() {
        obs_ws::soltar();
        return Salidas::default();
    }
    // Sin búfer configurado o sin cámara virtual OBS responde con error: cuenta como apagado.
    let opcional = |r: Result<bool, obs_ws::Fallo>| match r {
        Err(e) if e.codigo.is_some() => Ok(false),
        r => r,
    };
    let ws = obs_ws::con(|o| {
        Ok(Salidas {
            grabando: o.activa("GetRecordStatus")?,
            bufer: opcional(o.activa("GetReplayBufferStatus"))?,
            transmitiendo: o.activa("GetStreamStatus")?,
            camara: opcional(o.activa("GetVirtualCamStatus"))?,
        })
    });
    anotar_via(ws.as_ref().err());
    ws.unwrap_or_else(|_| salidas_de(&registro()))
}

/// Deja en el log por qué vía se controla OBS cuando cambia (sin repetirlo cada vez).
fn anotar_via(fallo: Option<&obs_ws::Fallo>) {
    static VIA: AtomicU8 = AtomicU8::new(0);
    let v = if fallo.is_none() { 1 } else { 2 };
    if VIA.swap(v, Ordering::Relaxed) != v {
        match fallo {
            None => tracing::info!("plus: OBS via obs-websocket (confirmed commands)"),
            Some(e) => tracing::info!("plus: OBS via keyboard shortcuts ({e})"),
        }
    }
}

/// Orden para OBS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accion {
    IniciarGrabacion,
    DetenerGrabacion,
    IniciarBufer,
    DetenerBufer,
    GuardarClip,
    IniciarDirecto,
    DetenerDirecto,
}

impl Accion {
    fn peticion(self) -> &'static str {
        match self {
            Accion::IniciarGrabacion => "StartRecord",
            Accion::DetenerGrabacion => "StopRecord",
            Accion::IniciarBufer => "StartReplayBuffer",
            Accion::DetenerBufer => "StopReplayBuffer",
            Accion::GuardarClip => "SaveReplayBuffer",
            Accion::IniciarDirecto => "StartStream",
            Accion::DetenerDirecto => "StopStream",
        }
    }

    fn atajo(self, p: &Perfil) -> Option<Atajo> {
        match self {
            Accion::IniciarGrabacion => p.iniciar_grabacion,
            Accion::DetenerGrabacion => p.detener_grabacion,
            Accion::IniciarBufer => p.iniciar_bufer,
            Accion::DetenerBufer => p.detener_bufer,
            Accion::GuardarClip => p.guardar_clip,
            Accion::IniciarDirecto => p.iniciar_directo,
            Accion::DetenerDirecto => p.detener_directo,
        }
    }

    /// ¿El registro de OBS ya refleja la orden? (`antes`: registro previo al atajo).
    pub fn hecha_en(self, antes: &str, ahora: &str) -> bool {
        let s = salidas_de(ahora);
        match self {
            Accion::IniciarGrabacion => s.grabando,
            Accion::DetenerGrabacion => !s.grabando,
            Accion::IniciarBufer => s.bufer,
            Accion::DetenerBufer => !s.bufer,
            Accion::GuardarClip => clips_pedidos(ahora) > clips_pedidos(antes),
            Accion::IniciarDirecto => s.transmitiendo,
            Accion::DetenerDirecto => !s.transmitiendo,
        }
    }
}

/// Veces que OBS empezó a guardar el búfer según su registro.
fn clips_pedidos(log: &str) -> usize {
    log.matches("Saving replay buffer").count()
}

/// Cómo llegó (o no) la orden a OBS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Via {
    /// Confirmada por obs-websocket.
    Websocket,
    /// Por atajo, y el registro de OBS lo confirma.
    Atajo,
    /// Atajo pulsado dos veces sin que OBS lo anotara.
    SinConfirmar,
    /// Una ventana de administrador delante descartó el atajo.
    Bloqueada,
    /// Sin obs-websocket y sin atajo para eso en el perfil.
    SinAtajo,
    /// OBS la rechazó (p. ej. guardar clip con el búfer apagado).
    Rechazada,
}

impl Via {
    pub fn llego(self) -> bool {
        matches!(self, Via::Websocket | Via::Atajo)
    }

    /// Aviso para el jugador cuando no llegó; `que`: «grabar», «parar la grabación»…
    pub fn explicar(self, que: &str) -> String {
        match self {
            Via::Websocket | Via::Atajo => String::new(),
            Via::SinConfirmar => t!("plus.obs.not_confirmed", action = que),
            Via::Bloqueada => aviso_admin().to_owned(),
            Via::SinAtajo => t!("plus.obs.no_shortcut", action = que),
            Via::Rechazada => t!("plus.obs.rejected", action = que),
        }
    }
}

/// Lo que tarda OBS como mucho en anotar un atajo en su registro.
const ESPERA_REGISTRO: Duration = Duration::from_secs(4);

/// Da la orden por obs-websocket; si no está, pulsa el atajo y comprueba en el registro de
/// OBS que llegó (lo repite una vez: los atajos de iniciar y parar no se alternan).
pub fn ordenar(a: Accion, perfil: Option<&Perfil>) -> Via {
    let ws = obs_ws::con(|o| o.pedir(a.peticion(), None));
    anotar_via(ws.as_ref().err().filter(|e| e.codigo.is_none()));
    match ws {
        Ok(_) => return Via::Websocket,
        // Ya estaba como se pedía.
        Err(e)
            if a != Accion::GuardarClip
                && matches!(e.codigo, Some(obs_ws::YA_EN_MARCHA | obs_ws::NO_EN_MARCHA)) =>
        {
            return Via::Websocket
        }
        Err(e) if e.codigo.is_some() => {
            tracing::warn!("plus: {e}");
            return Via::Rechazada;
        }
        Err(_) => {}
    }
    let Some(atajo) = perfil.and_then(|p| a.atajo(p)) else {
        return Via::SinAtajo;
    };
    for intento in 0..2 {
        let antes = registro();
        if !pulsar(atajo) {
            return Via::Bloqueada;
        }
        let limite = Instant::now() + ESPERA_REGISTRO;
        while Instant::now() < limite {
            std::thread::sleep(Duration::from_millis(200));
            if a.hecha_en(&antes, &registro()) {
                return Via::Atajo;
            }
        }
        if intento == 0 {
            tracing::warn!("plus: OBS did not log the shortcut ({a:?}): retrying");
        }
    }
    tracing::warn!("plus: OBS did not respond to the shortcut ({a:?})");
    Via::SinConfirmar
}

/// Pone la escena en OBS (obs-websocket o, sin él, el atajo que la escena tenga en OBS).
pub fn cambiar_escena(e: &Escena) {
    let datos = json!({"sceneName": e.nombre});
    match obs_ws::con(|o| o.pedir("SetCurrentProgramScene", Some(datos.clone()))) {
        Ok(_) => return,
        Err(f) if f.codigo.is_some() => {
            tracing::warn!("plus: {f}");
            return;
        }
        Err(_) => {}
    }
    match coleccion().and_then(|j| atajo_de_escena(&j, e)) {
        Some(a) => {
            pulsar(a);
        }
        None => tracing::info!(
            "plus: no obs-websocket and no shortcut for scene '{}': OBS stays on its scene",
            e.nombre
        ),
    }
}

// ------------------------------------------------------------------ control

/// Argumentos para abrir OBS. Usa el perfil y la colección que tenga activos; la escena solo
/// se pide si ya está en esa colección (si no, se crea al abrir, ver [`asegurar_escena_en_vivo`]).
pub fn argumentos_abrir(e: &Escena, en_coleccion: bool, grabar: bool, bufer: bool) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    if en_coleccion {
        args.extend(["--scene".into(), e.nombre.into()]);
    }
    if grabar {
        args.push("--startrecording".into());
    }
    if bufer {
        args.push("--startreplaybuffer".into());
    }
    args.extend([
        "--minimize-to-tray".into(),
        "--disable-shutdown-check".into(),
        "--disable-missing-files-check".into(),
    ]);
    args
}

/// Abre OBS en la bandeja, en la escena dada, grabando y/o con el búfer.
pub fn abrir(e: &Escena, grabar: bool, bufer: bool) -> Result<(), String> {
    let exe = exe().ok_or(t!("plus.obs.not_installed"))?;
    let args = argumentos_abrir(e, escena_en_coleccion(e), grabar, bufer);
    // Con OBS cerrado se puede encender obs-websocket: las órdenes siguientes ya no dependen
    // de atajos de teclado.
    match obs_ws::encender() {
        Ok(true) => tracing::info!("plus: obs-websocket enabled in OBS (127.0.0.1 only)"),
        Ok(false) => {}
        Err(err) => tracing::warn!("plus: could not enable obs-websocket: {err}"),
    }
    obs_ws::soltar();
    // OBS busca sus datos relativos a su carpeta.
    std::process::Command::new(&exe)
        .args(&args)
        .current_dir(exe.parent().unwrap_or(Path::new(".")))
        .spawn()
        .map(|hijo| recordar_nuestro(hijo.id()))
        .map_err(|err| t!("plus.obs.open_failed", error = err))
}

/// Dónde se apunta el OBS que abrió chiaki: si chiaki se reinicia con OBS grabando, lo
/// retoma (y lo cierra al salir) en vez de dejarlo grabando para siempre.
fn ruta_nuestro() -> PathBuf {
    crate::carpeta_datos().join("obs_de_chiaki.pid")
}

fn recordar_nuestro(pid: u32) {
    if let Err(e) = std::fs::write(ruta_nuestro(), pid.to_string()) {
        tracing::warn!("plus: could not save the PID of the OBS we opened: {e}");
    }
}

/// OBS ya cerrado: nada que retomar.
pub fn olvidar_nuestro() {
    let _ = std::fs::remove_file(ruta_nuestro());
}

/// ¿El OBS abierto es el que abrió chiaki (en esta sesión o en una anterior)?
pub fn es_nuestro() -> bool {
    std::fs::read_to_string(ruta_nuestro())
        .ok()
        .and_then(|t| t.trim().parse::<u32>().ok())
        .is_some_and(|pid| proceso::pids("obs64.exe").contains(&pid))
}

/// Aviso cuando Windows descarta el atajo (UIPI): una ventana de administrador delante.
pub fn aviso_admin() -> &'static str {
    t!("plus.obs.admin_window")
}

/// Espera máxima a que la ventana de administrador deje el primer plano.
#[cfg(windows)]
const ESPERA_FOCO: Duration = Duration::from_secs(8);

/// Linux: ¿corre como root? (UID efectivo de `/proc/<pid>/status`.)
#[cfg(not(windows))]
pub fn elevado(pid: Option<u32>) -> Option<bool> {
    let ruta = pid.map_or_else(|| "/proc/self/status".to_owned(), |p| format!("/proc/{p}/status"));
    let estado = std::fs::read_to_string(ruta).ok()?;
    // `Uid:  real  efectivo  guardado  sistema-de-archivos`
    let efectivo = estado
        .lines()
        .find_map(|l| l.strip_prefix("Uid:"))?
        .split_whitespace()
        .nth(1)?;
    Some(efectivo == "0")
}

/// ¿Ese proceso (o este, con `None`) corre como administrador? `None` si no se puede
/// saber: desde un proceso normal a menudo no se puede leer el token de uno elevado.
#[cfg(windows)]
pub fn elevado(pid: Option<u32>) -> Option<bool> {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    // SAFETY: consultas de solo lectura; cada handle abierto aquí se cierra y la salida de
    // GetTokenInformation es una TOKEN_ELEVATION con su tamaño real.
    unsafe {
        let (proceso, ajeno) = match pid {
            None => (GetCurrentProcess(), false),
            Some(p) => (
                OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, p).ok()?,
                true,
            ),
        };
        let mut token = HANDLE::default();
        let abierto = OpenProcessToken(proceso, TOKEN_QUERY, &mut token);
        if ajeno {
            let _ = CloseHandle(proceso);
        }
        abierto.ok()?;
        let mut e = TOKEN_ELEVATION::default();
        let mut n = 0u32;
        let r = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut e as *mut TOKEN_ELEVATION as *mut std::ffi::c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut n,
        );
        let _ = CloseHandle(token);
        r.ok()?;
        Some(e.TokenIsElevated != 0)
    }
}

/// ¿Descartaría Windows ahora una tecla simulada? Pasa si la ventana activa es de un
/// proceso elevado y este no lo es (UIPI); `SendInput` no avisa del fallo.
/// Linux no tiene UIPI: nunca.
#[cfg(not(windows))]
pub fn teclas_bloqueadas() -> bool {
    false
}

#[cfg(windows)]
pub fn teclas_bloqueadas() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    if elevado(None) == Some(true) {
        return false;
    }
    let mut pid = 0u32;
    // SAFETY: consultas sin efectos con un puntero de salida válido.
    unsafe {
        let h = GetForegroundWindow();
        if h.0.is_null() {
            return false;
        }
        GetWindowThreadProcessId(h, Some(&mut pid));
    }
    pid != 0 && pid != std::process::id() && elevado(Some(pid)) != Some(false)
}

/// Espera máxima a que sueltes las teclas F (y Alt) antes de pulsar un atajo.
#[cfg(windows)]
const ESPERA_TECLAS: Duration = Duration::from_millis(1500);

/// ¿Tienes pulsada ahora una tecla F1–F24 o Alt? OBS lee el estado real del teclado: con F9
/// aún pulsada, nuestro Ctrl+Shift+F11 se convertía también en Ctrl+Shift+F9 (pausar).
#[cfg(windows)]
fn teclas_f_pulsadas() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_F1, VK_F24, VK_MENU};
    // SAFETY: consulta sin efectos del estado del teclado.
    (VK_F1.0..=VK_F24.0)
        .chain([VK_MENU.0])
        .any(|vk| unsafe { GetAsyncKeyState(i32::from(vk)) } < 0)
}

/// Pulsa un atajo global (OBS lee el estado de las teclas aunque el foco esté en chiaki).
/// Antes espera a que sueltes las teclas F y Alt (hasta [`ESPERA_TECLAS`]).
/// Con una ventana de administrador delante espera hasta [`ESPERA_FOCO`] a que se vaya;
/// devuelve `false` si siguió ahí (la tecla se envía igual, pero Windows la descarta).
#[cfg(windows)]
pub fn pulsar(a: Atajo) -> bool {
    let soltar = Instant::now();
    while teclas_f_pulsadas() && soltar.elapsed() < ESPERA_TECLAS {
        std::thread::sleep(Duration::from_millis(30));
    }
    let inicio = Instant::now();
    let mut libre = !teclas_bloqueadas();
    if !libre {
        tracing::info!("plus: admin window in the foreground: waiting to press the shortcut");
        while !libre && inicio.elapsed() < ESPERA_FOCO {
            std::thread::sleep(Duration::from_millis(100));
            libre = !teclas_bloqueadas();
        }
        if !libre {
            tracing::warn!("plus: {}", aviso_admin());
        }
    }
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
        VIRTUAL_KEY, VK_CONTROL, VK_MENU, VK_SHIFT,
    };
    let tecla = |vk: VIRTUAL_KEY, arriba: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if arriba {
                    KEYEVENTF_KEYUP
                } else {
                    KEYBD_EVENT_FLAGS(0)
                },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let mods: Vec<VIRTUAL_KEY> = [(a.ctrl, VK_CONTROL), (a.shift, VK_SHIFT), (a.alt, VK_MENU)]
        .into_iter()
        .filter_map(|(si, k)| si.then_some(k))
        .collect();
    let mut abajo: Vec<INPUT> = mods.iter().map(|&k| tecla(k, false)).collect();
    abajo.push(tecla(VIRTUAL_KEY(a.vk), false));
    let mut suelta = vec![tecla(VIRTUAL_KEY(a.vk), true)];
    suelta.extend(mods.iter().rev().map(|&k| tecla(k, true)));
    // SAFETY: arreglos de INPUT válidos con su tamaño real.
    unsafe {
        SendInput(&abajo, std::mem::size_of::<INPUT>() as i32);
        // OBS sondea el teclado: mantener pulsado un momento.
        std::thread::sleep(Duration::from_millis(120));
        SendInput(&suelta, std::mem::size_of::<INPUT>() as i32);
    }
    libre
}

/// Linux: no hay forma general de pulsar un atajo global (Wayland no lo deja; en X11 haría
/// falta XTest). OBS se maneja por obs-websocket, que Axolot enciende al abrirlo.
#[cfg(not(windows))]
pub fn pulsar(a: Atajo) -> bool {
    tracing::warn!("plus: global shortcuts are not available on this platform ({a:?}); use obs-websocket");
    true
}

/// Linux: SIGINT a OBS, que desde 2024 lo trata como cerrar la ventana («UI: Properly handle
/// SIGINT on non-Windows platforms»); SIGTERM lo mata sin terminar la grabación. Pendiente de
/// probar con cada versión; si no basta, parar la grabación por obs-websocket antes.
#[cfg(not(windows))]
pub fn cerrar() {
    obs_ws::soltar();
    for pid in proceso::pids("obs64.exe") {
        let Ok(pid) = libc::pid_t::try_from(pid) else {
            continue;
        };
        // SAFETY: solo envía una señal a ese proceso.
        unsafe {
            libc::kill(pid, libc::SIGINT);
        }
    }
}

/// Cierra OBS con WM_CLOSE a su ventana principal (aunque esté oculta en la bandeja).
#[cfg(windows)]
pub fn cerrar() {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
    obs_ws::soltar();
    for h in proceso::ventanas(&proceso::pids("obs64.exe"), "OBS ") {
        // SAFETY: mensaje de cierre normal.
        unsafe {
            let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

/// Video más nuevo de la carpeta modificado desde `desde`.
pub fn video_nuevo(carpeta: &Path, desde: SystemTime) -> Option<PathBuf> {
    std::fs::read_dir(carpeta)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            let t = m.modified().ok()?;
            (m.is_file() && t >= desde && crate::clips::es_video(&e.path())).then(|| (t, e.path()))
        })
        .max_by_key(|(t, _)| *t)
        .map(|(_, p)| p)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Con OBS instalado con su instalador oficial, lo encuentra por el registro. `--ignored`.
    #[test]
    #[ignore]
    fn encuentra_obs_por_el_registro() {
        let p = candidatos();
        assert!(p.first().is_some_and(|p| p.is_file()), "{p:?}");
        assert!(instalado());
    }

    #[test]
    fn sabe_si_un_proceso_es_de_administrador() {
        // El propio proceso siempre se puede consultar, por pid o directamente.
        let yo = elevado(None);
        assert!(yo.is_some());
        assert_eq!(elevado(Some(std::process::id())), yo);
        // Un pid que no existe no se puede saber.
        assert_eq!(elevado(Some(u32::MAX - 3)), None);
        // Si este proceso es administrador, Windows nunca le descarta teclas.
        if yo == Some(true) {
            assert!(!teclas_bloqueadas());
        }
    }

    /// Carpeta temporal vacía para una prueba (no depende de ninguna unidad ni de este equipo).
    fn carpeta_de_prueba(nombre: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("axolot-obs-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn escribir(ruta: &Path, texto: &str) {
        std::fs::create_dir_all(ruta.parent().unwrap()).unwrap();
        std::fs::write(ruta, texto).unwrap();
    }

    #[test]
    fn lee_el_perfil_y_la_coleccion_activos() {
        let global = "[General]\nLanguage=es-ES\n\n[Basic]\nProfile=Viejo\nProfileDir=Viejo\n\
                      SceneCollection=Escenas viejas\nSceneCollectionFile=Escenas_viejas\n";
        let user = "\u{feff}[Basic]\r\nProfile=Mi perfil\r\nProfileDir=Mi_perfil\r\n\
                    SceneCollection=Mis escenas\r\nSceneCollectionFile=Mis_escenas\r\n";
        // OBS 31 o más nuevo: manda user.ini (global.ini queda con lo de antes de migrar).
        let a = activos_de(Some(user), Some(global));
        assert_eq!(a.perfil_dir.as_deref(), Some("Mi_perfil"));
        assert_eq!(a.coleccion.as_deref(), Some("Mis escenas"));
        // OBS 30 o anterior: solo global.ini.
        let a = activos_de(None, Some(global));
        assert_eq!(a.perfil.as_deref(), Some("Viejo"));
        assert_eq!(a.coleccion_archivo.as_deref(), Some("Escenas_viejas"));
        assert_eq!(activos_de(None, None), Activos::default());
        assert_eq!(
            activos_de(Some("[Basic]\nProfileDir=\n"), None),
            Activos::default()
        );
    }

    #[test]
    fn encuentra_los_archivos_activos_en_cualquier_carpeta() {
        // Nombres con espacios, tildes y emoji, como los que deja OBS en otros idiomas.
        let base = carpeta_de_prueba("activos");
        let perfiles = base.join("basic").join("profiles");
        escribir(
            &perfiles.join("Sin_título").join("basic.ini"),
            "[General]\nName=Sin título\n",
        );
        escribir(
            &perfiles.join("Juegos_🎮").join("basic.ini"),
            "[General]\nName=Juegos 🎮\n",
        );
        let escenas = base.join("basic").join("scenes");
        escribir(
            &escenas.join("Sin_título.json"),
            r#"{"name": "Sin título", "sources": []}"#,
        );
        escribir(
            &escenas.join("Directo.json"),
            r#"{"name": "Directo", "sources": []}"#,
        );

        let por_carpeta = Activos {
            perfil_dir: Some("Juegos_🎮".into()),
            coleccion_archivo: Some("Directo".into()),
            ..Activos::default()
        };
        assert_eq!(
            ruta_perfil_en(&base, &por_carpeta),
            Some(perfiles.join("Juegos_🎮").join("basic.ini"))
        );
        assert_eq!(
            ruta_coleccion_en(&base, &por_carpeta),
            Some(escenas.join("Directo.json"))
        );
        // Sin carpeta (o con una que ya no existe): por el nombre.
        let por_nombre = Activos {
            perfil: Some("Sin título".into()),
            perfil_dir: Some("Borrado".into()),
            coleccion: Some("Sin título".into()),
            ..Activos::default()
        };
        assert_eq!(
            ruta_perfil_en(&base, &por_nombre),
            Some(perfiles.join("Sin_título").join("basic.ini"))
        );
        assert_eq!(
            ruta_coleccion_en(&base, &por_nombre),
            Some(escenas.join("Sin_título.json"))
        );
        // Con dos perfiles y nada activo no se adivina.
        assert_eq!(ruta_perfil_en(&base, &Activos::default()), None);
        // OBS sin configurar (nunca abierto): nada.
        let vacia = carpeta_de_prueba("activos-vacia");
        assert_eq!(ruta_perfil_en(&vacia, &por_nombre), None);
        assert_eq!(ruta_coleccion_en(&vacia, &por_nombre), None);
        // Con un solo perfil, ese.
        escribir(
            &vacia
                .join("basic")
                .join("profiles")
                .join("X")
                .join("basic.ini"),
            "[General]\nName=X\n",
        );
        assert!(ruta_perfil_en(&vacia, &Activos::default()).is_some());
        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_dir_all(&vacia);
    }

    #[test]
    fn crea_la_escena_por_obs_websocket() {
        use std::sync::{Arc, Mutex};
        let pedidas: Arc<Mutex<Vec<(String, Json)>>> = Arc::default();
        let anotar = Arc::clone(&pedidas);
        let puerto = obs_ws::servidor_de_prueba(move |tipo, datos| {
            anotar
                .lock()
                .unwrap()
                .push((tipo.to_owned(), datos.clone()));
            match tipo {
                "GetSceneList" => (100, json!({"scenes": [{"sceneName": "Escena"}]})),
                "CreateScene" => (100, json!({"sceneUuid": "u"})),
                "CreateInput" => (100, json!({"inputUuid": "i", "sceneItemId": 7})),
                "GetVideoSettings" => (100, json!({"baseWidth": 2560, "baseHeight": 1440})),
                "SetSceneItemTransform" => (100, Json::Null),
                _ => (204, Json::Null),
            }
        });
        let mut o = obs_ws::Obs::conectar(puerto, None).unwrap();
        assert_eq!(
            crear_escena(&mut o, &ESCENA_CHIAKI, "game_capture"),
            Ok(true)
        );
        let p = pedidas.lock().unwrap().clone();
        let tipos: Vec<&str> = p.iter().map(|(t, _)| t.as_str()).collect();
        assert_eq!(
            tipos,
            [
                "GetSceneList",
                "CreateScene",
                "CreateInput",
                "GetVideoSettings",
                "SetSceneItemTransform"
            ]
        );
        assert_eq!(p[2].1["inputKind"], "game_capture");
        assert_eq!(p[2].1["inputSettings"]["window"], ESCENA_CHIAKI.ventana);
        let t = &p[4].1["sceneItemTransform"];
        assert_eq!(t["boundsWidth"].as_f64(), Some(2560.0));
        assert_eq!(t["boundsHeight"].as_f64(), Some(1440.0));
        assert_eq!(t["boundsType"], "OBS_BOUNDS_SCALE_INNER");
    }

    #[test]
    fn no_duplica_la_escena_y_reusa_la_fuente() {
        // Ya está: no se toca nada.
        let puerto = obs_ws::servidor_de_prueba(|tipo, _| match tipo {
            "GetSceneList" => (
                100,
                json!({"scenes": [{"sceneName": ESCENA_CHIAKI.nombre}]}),
            ),
            _ => (500, Json::Null),
        });
        let mut o = obs_ws::Obs::conectar(puerto, None).unwrap();
        assert_eq!(
            crear_escena(&mut o, &ESCENA_CHIAKI, "game_capture"),
            Ok(false)
        );
        // La fuente existe en otra escena: se añade la misma a la nueva.
        let puerto = obs_ws::servidor_de_prueba(|tipo, datos| match tipo {
            "GetSceneList" => (100, json!({"scenes": []})),
            "CreateScene" => (100, Json::Null),
            "CreateInput" => (obs_ws::YA_EXISTE, Json::Null),
            "CreateSceneItem" if datos["sourceName"] == ESCENA_CHIAKI.fuente => {
                (100, json!({"sceneItemId": 3}))
            }
            // Lienzo sin medidas: la captura queda como la ponga OBS.
            "GetVideoSettings" => (100, json!({})),
            _ => (204, Json::Null),
        });
        let mut o = obs_ws::Obs::conectar(puerto, None).unwrap();
        assert_eq!(
            crear_escena(&mut o, &ESCENA_CHIAKI, "game_capture"),
            Ok(true)
        );
        // OBS sin ese tipo de fuente: error con su código, sin pánico.
        let puerto = obs_ws::servidor_de_prueba(|tipo, _| match tipo {
            "GetSceneList" => (100, json!({"scenes": []})),
            "CreateScene" => (100, Json::Null),
            _ => (605, Json::Null),
        });
        let mut o = obs_ws::Obs::conectar(puerto, None).unwrap();
        assert_eq!(
            crear_escena(&mut o, &ESCENA_CHIAKI, "game_capture")
                .unwrap_err()
                .codigo,
            Some(605)
        );
    }

    #[test]
    fn atajo_de_la_escena_segun_la_coleccion() {
        let j = json!({"sources": [
            {"name": ESCENA_CHIAKI.nombre, "hotkeys": {"OBSBasic.SelectScene":
                [{"key": "OBS_KEY_6", "control": true, "alt": true}]}},
            {"name": ESCENA_CAPTURADORA.nombre, "hotkeys": {"OBSBasic.SelectScene": []}}
        ]});
        assert_eq!(
            atajo_de_escena(&j, &ESCENA_CHIAKI),
            Some(Atajo {
                vk: b'6' as u16,
                ctrl: true,
                shift: false,
                alt: true
            })
        );
        // Sin atajo puesto en OBS no se pulsa nada.
        assert_eq!(atajo_de_escena(&j, &ESCENA_CAPTURADORA), None);
        assert_eq!(atajo_de_escena(&json!({}), &ESCENA_CHIAKI), None);
    }

    #[test]
    fn abre_obs_sin_imponer_perfil_ni_coleccion() {
        let a = argumentos_abrir(&ESCENA_CHIAKI, true, true, true);
        assert!(!a.iter().any(|x| x == "--profile" || x == "--collection"));
        assert!(a.windows(2).any(|w| w == ["--scene", ESCENA_CHIAKI.nombre]));
        assert!(a.iter().any(|x| x == "--startrecording"));
        assert!(a.iter().any(|x| x == "--startreplaybuffer"));
        // Sin la escena en la colección no se pide (se crea al abrir).
        let a = argumentos_abrir(&ESCENA_CHIAKI, false, false, true);
        assert!(!a.iter().any(|x| x == "--scene" || x == "--startrecording"));
    }

    #[test]
    fn lee_la_grabacion_del_registro_en_cualquier_formato() {
        // Hybrid MP4 (el de fábrica desde OBS 30.2), con espacios, apóstrofo y tildes.
        let log = "10:00:00.000: [mp4 output: 'adv_file_output'] Writing Hybrid MP4/MOV file 'E:/Vídeos/Partida de Ana's 2026-01-02 10-00-00.mp4'...\n\
                   10:00:00.100: ==== Recording Start ===============================================\n";
        let r = grabacion_del_registro(log).unwrap();
        assert_eq!(
            r.file_name().unwrap(),
            "Partida de Ana's 2026-01-02 10-00-00.mp4"
        );
        // MKV con el muxer de FFmpeg y una grabación anterior en el mismo registro.
        let log = format!(
            "{log}10:30:00.000: ==== Recording Stop ================================================\n\
             11:00:00.000: ==== Recording Start ===============================================\n\
             11:00:00.050: [ffmpeg muxer: 'simple_file_output'] Writing file '//servidor/videos/2026-01-02 11-00-00.mkv'...\n\
             11:05:00.000: [ffmpeg muxer: 'Búfer de repetición'] Wrote replay buffer to '//servidor/videos/Replay 2026-01-02 11-05-00.mkv'\n"
        );
        let r = grabacion_del_registro(&log).unwrap();
        assert_eq!(r.file_name().unwrap(), "2026-01-02 11-00-00.mkv");
        // Sin grabaciones o sin línea de archivo: nada (no se adivina).
        assert_eq!(
            grabacion_del_registro("==== Replay Buffer Start ====\n"),
            None
        );
        assert_eq!(
            grabacion_del_registro(
                "x Writing file 'a.mp4'...\n==== Recording Stop\n==== Recording Start\n"
            ),
            None
        );
        assert_eq!(ruta_en_linea("Writing file ''...", "Writing file '"), None);
    }

    #[test]
    fn lee_perfil_y_atajos() {
        let t = "[General]\nName=Perfil de prueba\n[Output]\nMode=Advanced\n[AdvOut]\nRecFilePath=E:/Grabaciones de prueba\nRecRB=true\nRecRBTime=30\n[SimpleOutput]\nRecRBPrefix=Repetición\n[Hotkeys]\nOBSBasic.StartRecording={\"bindings\":[{\"key\":\"OBS_KEY_F8\",\"control\":true,\"shift\":true}]}\nOBSBasic.SaveReplayBuffer={\"bindings\":[{\"key\":\"OBS_KEY_F11\",\"control\":true,\"shift\":true}]}\n";
        let p = perfil_de(t);
        assert_eq!(p.nombre, "Perfil de prueba");
        assert_eq!(p.segundos_bufer, Some(30));
        assert!(p.bufer && p.bufer_posible);
        assert_eq!(p.prefijo_clips, "Repetición");
        assert_eq!(
            p.carpeta.as_deref().and_then(Path::file_name),
            Some(std::ffi::OsStr::new("Grabaciones de prueba"))
        );
        #[cfg(windows)]
        assert_eq!(p.carpeta, Some(PathBuf::from(r"E:\Grabaciones de prueba")));
        assert_eq!(
            p.iniciar_grabacion,
            Some(Atajo {
                vk: 0x77,
                ctrl: true,
                shift: true,
                alt: false
            })
        );
        assert_eq!(p.guardar_clip.unwrap().vk, 0x7A);
        assert_eq!(p.detener_bufer, None);
        assert_eq!(vk_de_obs("OBS_KEY_6"), Some(b'6' as u16));
        assert_eq!(vk_de_obs("OBS_KEY_NUMPLUS"), None);
    }

    #[test]
    fn perfil_de_fabrica_y_salidas_sin_bufer() {
        // Un perfil recién creado casi no tiene claves: lo de fábrica de OBS.
        let p = perfil_de("[General]\nName=Sin título\n");
        assert_eq!(p.carpeta, None, "la carpeta de fábrica la pone perfil()");
        assert_eq!(p.segundos_bufer, Some(BUFER_DE_FABRICA));
        assert_eq!(p.prefijo_clips, PREFIJO_CLIPS);
        assert!(!p.bufer && p.bufer_posible);
        // Modo avanzado con salida FFmpeg: graba en FFFilePath y no admite búfer.
        let ff =
            "[Output]\nMode=Advanced\n[AdvOut]\nRecType=FFmpeg\nRecFilePath=/a\nFFFilePath=/b\n";
        let p = perfil_de(ff);
        assert_eq!(
            p.carpeta.as_deref().and_then(Path::file_name),
            Some(std::ffi::OsStr::new("b"))
        );
        assert!(!p.bufer_posible);
        // Modo sencillo sin pérdida: tampoco.
        assert!(!perfil_de("[SimpleOutput]\nRecQuality=Lossless\n").bufer_posible);
        assert!(perfil_de("[SimpleOutput]\nRecQuality=Stream\n").bufer_posible);
    }

    #[test]
    fn amplia_el_bufer_sin_tocar_lo_demas() {
        let t = "\u{feff}[General]\r\nName=Perfil de prueba\r\n\r\n[Output]\r\nMode=Advanced\r\n\r\n\
                 [AdvOut]\r\nRecRB=true\r\nRecRBTime=30\r\nRecRBSize=256\r\n\r\n[Hotkeys]\r\nX=1\r\n";
        let n = con_bufer(t, 300, 2048);
        assert!(n.starts_with('\u{feff}'), "BOM");
        assert_eq!(perfil_de(&n).segundos_bufer, Some(300));
        assert_eq!(ini(&n, "AdvOut", "RecRBSize").as_deref(), Some("2048"));
        assert_eq!(
            n.matches("RecRBTime").count(),
            1,
            "cambia la línea, no la repite"
        );
        assert_eq!(
            n.replace("RecRBTime=300", "RecRBTime=30")
                .replace("RecRBSize=2048", "RecRBSize=256"),
            t,
            "el resto, igual"
        );
        // Ya era más grande: no se toca.
        assert_eq!(
            con_bufer(&n.replace("=300", "=600"), 300, 2048),
            n.replace("=300", "=600")
        );
        // Sin la clave: se añade al final de su sección, antes de la línea vacía.
        let sin = "[Output]\nMode=Simple\n\n[SimpleOutput]\nRecRB=true\n\n[Video]\nA=1\n";
        let n = con_bufer(sin, 300, 2048);
        assert_eq!(
            n,
            "[Output]\nMode=Simple\n\n[SimpleOutput]\nRecRB=true\nRecRBTime=300\nRecRBSize=2048\n\n[Video]\nA=1\n"
        );
        // Sin la sección: va al final.
        assert_eq!(
            fijar_ini("[A]\nx=1\n", "B", "y", "2"),
            "[A]\nx=1\n\n[B]\ny=2\n"
        );
        // Perfil de fábrica de OBS: búfer apagado y sin claves. Se enciende.
        let fabrica = "[General]\nName=Sin título\n\n[Output]\nMode=Simple\n";
        let n = con_bufer(fabrica, 300, 2048);
        let p = perfil_de(&n);
        assert!(p.bufer, "{n}");
        assert_eq!(p.segundos_bufer, Some(300));
        assert_eq!(
            ini(&n, "SimpleOutput", "RecRBSize").as_deref(),
            Some("2048")
        );
        // Apagado a mano en modo avanzado: también.
        let apagado =
            "[Output]\nMode=Advanced\n\n[AdvOut]\nRecRB=false\nRecRBTime=600\nRecRBSize=4096\n";
        assert_eq!(
            con_bufer(apagado, 300, 2048),
            apagado.replace("RecRB=false", "RecRB=true")
        );
    }

    #[test]
    fn estado_desde_el_registro() {
        assert_eq!(salidas_de(""), Salidas::default());
        let s = salidas_de(
            "==== Replay Buffer Start ====\n==== Recording Start ====\n==== Recording Stop ====\n==== Recording Start ====\n",
        );
        assert!(s.grabando && s.bufer && !s.transmitiendo && !s.ajenas());
        let s = salidas_de("==== Virtual Camera Start ====\n==== Replay Buffer Start ====\n==== Replay Buffer Stop ====\n");
        assert!(!s.bufer && s.camara && s.ajenas());
    }

    #[test]
    fn comprueba_el_atajo_en_el_registro() {
        let antes = "==== Replay Buffer Start ====\n";
        let grabando = format!("{antes}==== Recording Start ====\n");
        assert!(!Accion::IniciarGrabacion.hecha_en(antes, antes));
        assert!(Accion::IniciarGrabacion.hecha_en(antes, &grabando));
        assert!(Accion::DetenerGrabacion.hecha_en(&grabando, antes));
        assert!(!Accion::DetenerBufer.hecha_en(antes, antes));
        let clip = format!("{grabando}Saving replay buffer due to hotkey\n");
        assert!(!Accion::GuardarClip.hecha_en(&grabando, &grabando));
        assert!(Accion::GuardarClip.hecha_en(&grabando, &clip));
        assert!(!Accion::GuardarClip.hecha_en(&clip, &clip));
    }

    #[test]
    fn sabe_si_la_grabacion_quedo_en_pausa() {
        assert!(!en_pausa_de(""));
        let inicio = "==== Recording Start ====\n";
        assert!(!en_pausa_de(inicio));
        let pausa = format!("{inicio}19:54:38.632: Pausing recording due to hotkey\n");
        assert!(en_pausa_de(&pausa));
        assert!(!en_pausa_de(&format!(
            "{pausa}19:55:02.242: Unpausing recording due to hotkey\n"
        )));
        assert!(!en_pausa_de(&format!("{pausa}==== Recording Stop ====\n")));
        let t = "[Hotkeys]\nOBSBasic.UnpauseRecording={\"bindings\":[{\"key\":\"OBS_KEY_F9\",\"control\":true,\"shift\":true}]}\n";
        assert_eq!(perfil_de(t).reanudar_grabacion.map(|a| a.vk), Some(0x78));
    }

    #[test]
    fn explica_por_que_no_llego() {
        assert!(Via::Websocket.llego() && Via::Atajo.llego());
        assert!(!Via::SinConfirmar.llego());
        chiaki_i18n::usar("es-419");
        assert_eq!(Via::Bloqueada.explicar("grabar"), aviso_admin());
        assert_eq!(
            Via::SinAtajo.explicar("grabar"),
            "OBS no tiene atajo para grabar"
        );
    }

    #[test]
    fn directo_por_gpu_del_mismo_fabricante() {
        // Un perfil que graba con AMF y tiene el directo en x264 (lo de fábrica).
        let t = "\u{feff}[Output]\r\nMode=Advanced\r\n\r\n[AdvOut]\r\nEncoder=obs_x264\r\n\
                 RecEncoder=av1_texture_amf\r\nRecRB=true\r\n";
        let (n, c) = con_directo_por_gpu(t);
        assert_eq!(c, Some("h264_texture_amf"));
        assert_eq!(
            ini(&n, "AdvOut", "Encoder").as_deref(),
            Some("h264_texture_amf")
        );
        assert_eq!(
            n.replace("h264_texture_amf", "obs_x264"),
            t,
            "el resto, igual"
        );
        // Ya por GPU (o elegido a mano): no se toca.
        assert_eq!(con_directo_por_gpu(&n), (n.clone(), None));
        // Grabación por CPU: no se sabe qué GPU hay.
        let cpu = "[Output]\nMode=Advanced\n\n[AdvOut]\nRecEncoder=obs_x264\n";
        assert_eq!(con_directo_por_gpu(cpu).1, None);
        // Sin la clave de directo (x264 de fábrica) y NVIDIA.
        let nv = "[Output]\nMode=Advanced\n\n[AdvOut]\nRecEncoder=obs_nvenc_av1_tex\n";
        assert_eq!(con_directo_por_gpu(nv).1, Some("obs_nvenc_h264_tex"));
        assert_eq!(h264_de_gpu("jim_av1_nvenc", true), Some("jim_nvenc"));
        assert_eq!(h264_de_gpu("obs_qsv11_av1", true), Some("obs_qsv11_v2"));
        // Modo sencillo.
        let s = "[Output]\nMode=Simple\n\n[SimpleOutput]\nStreamEncoder=x264\nRecEncoder=amd_av1\n";
        let (n, c) = con_directo_por_gpu(s);
        assert_eq!(c, Some("amd"));
        assert_eq!(
            ini(&n, "SimpleOutput", "StreamEncoder").as_deref(),
            Some("amd")
        );
        // Ajustes del directo: tasa constante que admiten todas las plataformas.
        let j = ajustes_directo("h264_texture_amf");
        assert_eq!(j["rate_control"], "CBR");
        assert_eq!(j["bitrate"], KBPS_DIRECTO);
        assert_eq!(j["keyint_sec"], 2);
        assert!(ajustes_directo("obs_nvenc_h264_tex")
            .get("preset")
            .is_none());
    }

    #[test]
    fn plataforma_del_directo_sin_sacar_la_clave() {
        chiaki_i18n::usar("es-419");
        let sin_clave = json!({"streamServiceType": "rtmp_common",
            "streamServiceSettings": {"service": "Twitch", "server": "auto", "key": ""}});
        assert_eq!(plataforma_de(&sin_clave), None);
        let twitch = json!({"streamServiceType": "rtmp_common",
            "streamServiceSettings": {"service": "Twitch", "server": "auto", "key": "live_123_secreto"}});
        let p = plataforma_de(&twitch).unwrap();
        assert_eq!(p, "Twitch");
        assert!(!p.contains("secreto"));
        let kick = json!({"streamServiceType": "rtmp_custom", "streamServiceSettings":
            {"server": "rtmps://fa723fc1b171.global-contribute.live-video.net/app", "key": "sk_x"}});
        assert_eq!(plataforma_de(&kick).as_deref(), Some("tu servidor"));
        let kick = json!({"streamServiceType": "rtmp_custom",
            "streamServiceSettings": {"server": "rtmps://ingest.kick.com/app", "key": "sk_x"}});
        assert_eq!(plataforma_de(&kick).as_deref(), Some("Kick"));
        let sin_servidor = json!({"streamServiceType": "rtmp_custom",
            "streamServiceSettings": {"server": "", "key": "x"}});
        assert_eq!(plataforma_de(&sin_servidor), None);
        assert_eq!(plataforma_de(&Json::Null), None);
    }

    #[test]
    fn lee_el_estado_del_directo() {
        let j = json!({"outputActive": true, "outputReconnecting": false,
            "outputDuration": 754_000, "outputSkippedFrames": 3, "outputTotalFrames": 45240});
        let d = directo_de(&j);
        assert!(d.activo && !d.reconectando);
        assert_eq!(d.duracion, Duration::from_secs(754));
        assert_eq!((d.saltados, d.total), (3, 45240));
        assert_eq!(directo_de(&Json::Null), Directo::default());
        assert_eq!(Accion::IniciarDirecto.peticion(), "StartStream");
        assert_eq!(Accion::DetenerDirecto.peticion(), "StopStream");
        let log = "==== Streaming Start ====\n";
        assert!(Accion::IniciarDirecto.hecha_en("", log));
        assert!(!Accion::DetenerDirecto.hecha_en("", log));
    }

    /// Con el OBS de verdad abierto y solo lecturas (no empieza ningún directo ni toca el
    /// perfil): plataforma (sin la clave), estado del directo y qué codificador pondría.
    /// `cargo test -p chiaki-plus directo_real -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn directo_real() {
        println!("plataforma: {:?}", plataforma());
        println!("directo: {:?}", directo());
        let t = std::fs::read_to_string(ruta_perfil().expect("OBS sin perfil")).unwrap();
        println!(
            "perfil: directo {:?} · grabación {:?} → pondría {:?}",
            ini(&t, "AdvOut", "Encoder"),
            ini(&t, "AdvOut", "RecEncoder"),
            con_directo_por_gpu(&t).1
        );
    }

    #[test]
    fn captura_al_dia_tras_el_cambio_de_nombre() {
        let mut j = json!({"sources": [
            {"name": "PS5 - chiaki", "settings": {"window": "chiaki-gpu-video:ChiakiGpuVideoSink:chiaki.exe"}},
            {"name": "Otra", "settings": {"window": "x:y:chiaki.exe"}}
        ]});
        assert!(ventana_al_dia(&mut j, &ESCENA_CHIAKI));
        assert_eq!(j["sources"][0]["settings"]["window"], ESCENA_CHIAKI.ventana);
        assert_eq!(
            j["sources"][1]["settings"]["window"], "x:y:chiaki.exe",
            "otras, igual"
        );
        assert!(!ventana_al_dia(&mut j, &ESCENA_CHIAKI), "ya al día");
        // Una ventana elegida a mano en OBS (otro exe) no se toca.
        let mut m =
            json!({"sources": [{"name": "PS5 - chiaki", "settings": {"window": "a:b:obs.exe"}}]});
        assert!(!ventana_al_dia(&mut m, &ESCENA_CHIAKI));
        assert!(ESCENA_CAPTURADORA.ventana.ends_with(":axolot.exe"));
    }
}
