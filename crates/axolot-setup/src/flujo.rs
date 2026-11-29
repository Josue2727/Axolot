//! Lo que hace el instalador, sin la interfaz: qué hay instalado, qué se va a hacer (el
//! [`Plan`]), instalar, instalar como administrador y desinstalar. Lo usan la ventana
//! ([`crate::ventana`]), los diálogos de Windows ([`crate::clasico`]) y el modo silencioso.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use chiaki_i18n::t;

use crate::sistema::{self, Alcance, ConMsi, Registrada};
use crate::{instalar, paquete};

/// Lo que hay instalado y lo que se propone hacer.
#[derive(Debug, Clone)]
pub struct Plan {
    pub alcance: Alcance,
    /// Ya está instalado así: una actualización va en el mismo modo.
    pub alcance_fijo: bool,
    pub destino: PathBuf,
    /// Se pasó `--destino` o ya está instalado ahí.
    pub destino_fijo: bool,
    /// La versión instalada (con este instalador o con el `.msi`).
    pub anterior: Option<String>,
    /// Instalado con el `.msi`: se quita antes (en su misma carpeta, así los datos se quedan).
    pub msi: Option<ConMsi>,
    /// Cómo empieza la casilla del escritorio: la primera vez, sí; al actualizar, lo que había.
    pub escritorio: bool,
    /// Axolot está abierto desde la carpeta (se actualiza igual; hay que reabrirlo).
    pub abierto: bool,
}

impl Plan {
    /// La carpeta para `alcance` si no está fija (al cambiar el alcance en la ventana).
    pub fn destino_para(&self, alcance: Alcance) -> PathBuf {
        if self.destino_fijo {
            self.destino.clone()
        } else {
            sistema::carpeta_instalacion(alcance).unwrap_or_else(|_| self.destino.clone())
        }
    }
}

/// Lo que se eligió (en la ventana, en los diálogos o con las opciones).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Eleccion {
    pub alcance: Alcance,
    pub destino: PathBuf,
    /// Acceso del escritorio: crear, quitar o (None) dejar el que haya.
    pub escritorio: Option<bool>,
    pub sin_accesos: bool,
    pub sin_registro: bool,
}

/// Mira qué hay instalado y arma el plan. `todos`: se pidió `--todos`. Falla si eso choca con
/// lo instalado.
pub fn planear(todos: bool, destino: Option<&Path>) -> Result<Plan, String> {
    planear_con(sistema::alguna_registrada(), sistema::msi_instalado(), todos, destino)
}

fn planear_con(
    exe: Option<Registrada>,
    msi: Option<ConMsi>,
    todos: bool,
    destino: Option<&Path>,
) -> Result<Plan, String> {
    let (alcance, alcance_fijo) = match (&exe, &msi) {
        (Some(e), _) => (e.alcance, true),
        (None, Some(m)) => (m.alcance, true),
        (None, None) => (if todos { Alcance::Todos } else { Alcance::Usuario }, false),
    };
    if todos && alcance_fijo && alcance == Alcance::Usuario {
        return Err("Axolot is installed only for the current user: uninstall it first to \
                    install it for all users"
            .into());
    }
    let ya = exe
        .as_ref()
        .map(|e| e.carpeta.clone())
        .or_else(|| msi.as_ref().and_then(|m| m.carpeta.clone()));
    let (destino, destino_fijo) = match (destino, ya) {
        (Some(d), _) => (d.to_path_buf(), true),
        (None, Some(d)) => (d, true),
        (None, None) => (
            sistema::carpeta_instalacion(alcance).map_err(|e| format!("install folder: {e}"))?,
            false,
        ),
    };
    let anterior = exe
        .as_ref()
        .map(|e| e.version.clone())
        .or_else(|| msi.as_ref().map(|m| m.version.clone()));
    let escritorio = if anterior.is_some() {
        sistema::acceso_escritorio(alcance)
            .map(|l| l.exists())
            .unwrap_or(false)
    } else {
        true
    };
    let abierto = instalar::axolot_abierto(&destino);
    Ok(Plan {
        alcance,
        alcance_fijo,
        destino,
        destino_fijo,
        anterior,
        msi,
        escritorio,
        abierto,
    })
}

/// Los pasos, para la barra de avance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paso {
    QuitandoMsi = 0,
    Archivos = 1,
    Accesos = 2,
}

impl Paso {
    pub fn texto(self) -> &'static str {
        match self {
            Paso::QuitandoMsi => t!("setup.step_msi"),
            Paso::Archivos => t!("setup.step_files"),
            Paso::Accesos => t!("setup.step_shortcuts"),
        }
    }

    fn de(n: u32) -> Paso {
        match n {
            0 => Paso::QuitandoMsi,
            1 => Paso::Archivos,
            _ => Paso::Accesos,
        }
    }
}

/// El avance compartido entre el trabajo y la interfaz: el paso y sus milésimas (0–1000).
#[derive(Debug)]
pub struct Avance {
    milesimas: AtomicU32,
    paso: AtomicU32,
    /// Windows está preguntando si se da permiso de administrador.
    esperando_permiso: AtomicBool,
}

impl Default for Avance {
    fn default() -> Self {
        Avance {
            milesimas: AtomicU32::new(0),
            paso: AtomicU32::new(Paso::Archivos as u32),
            esperando_permiso: AtomicBool::new(false),
        }
    }
}

impl Avance {
    pub fn poner(&self, paso: Paso, milesimas: u32) {
        self.paso.store(paso as u32, Ordering::Relaxed);
        self.milesimas.store(milesimas.min(1000), Ordering::Relaxed);
    }

    pub fn paso(&self) -> Paso {
        Paso::de(self.paso.load(Ordering::Relaxed))
    }

    pub fn milesimas(&self) -> u32 {
        self.milesimas.load(Ordering::Relaxed)
    }

    pub fn esperando_permiso(&self) -> bool {
        self.esperando_permiso.load(Ordering::Relaxed)
    }

    pub fn esperar_permiso(&self, si: bool) {
        self.esperando_permiso.store(si, Ordering::Relaxed);
    }
}

/// Instala todo: quita el `.msi` si estaba, los archivos, los accesos y el registro. Devuelve
/// si Axolot estaba abierto (hace falta reabrirlo).
pub fn instalar_todo(
    exe: &Path,
    e: &Eleccion,
    msi: Option<&ConMsi>,
    avance: &Avance,
) -> Result<bool, String> {
    let total = paquete::pie_de(exe)
        .map_err(|e| format!("cannot read this installer: {e}"))?
        .ok_or("this installer has no package inside (build it with --empaquetar)")?
        .total
        .max(1);
    if e.alcance == Alcance::Todos && !sistema::elevado() {
        return Err("installing for all users needs administrator rights".into());
    }
    if let Some(m) = msi {
        avance.poner(Paso::QuitandoMsi, 0);
        sistema::quitar_msi(&m.codigo)
            .map_err(|err| format!("cannot remove the .msi version: {err}"))?;
    }
    avance.poner(Paso::Archivos, 0);
    let para_todos = e.alcance == Alcance::Todos;
    let hecho = instalar::instalar(exe, &e.destino, para_todos, |n| {
        avance.poner(Paso::Archivos, (n.saturating_mul(1000) / total) as u32);
    })
    .map_err(|err| format!("cannot install to {}: {err}", e.destino.display()))?;
    avance.poner(Paso::Accesos, 1000);
    if !e.sin_accesos {
        let app = e.destino.join(instalar::EXE);
        let inicio =
            sistema::acceso_inicio(e.alcance).map_err(|err| format!("Start menu: {err}"))?;
        sistema::crear_acceso(&inicio, &app, t!("setup.shortcut"))
            .map_err(|err| format!("Start menu shortcut: {err}"))?;
        let lnk =
            sistema::acceso_escritorio(e.alcance).map_err(|err| format!("Desktop: {err}"))?;
        match e.escritorio {
            Some(true) => sistema::crear_acceso(&lnk, &app, t!("setup.shortcut"))
                .map_err(|err| format!("desktop shortcut: {err}"))?,
            Some(false) => sistema::quitar_acceso(&lnk, &e.destino),
            None => {}
        }
    }
    if !e.sin_registro {
        sistema::registrar(e.alcance, &e.destino, hecho.bytes)
            .map_err(|err| format!("Installed apps entry: {err}"))?;
    }
    Ok(hecho.en_uso)
}

/// Cómo terminó la instalación como administrador.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComoAdministrador {
    /// Instalado; `true` si Axolot estaba abierto.
    Hecho(bool),
    /// En la pregunta de Windows se dijo que no.
    SinPermiso,
}

/// Los argumentos del instalador como administrador: el modo silencioso con lo elegido, y el
/// informe donde va contando.
pub fn argumentos_elevado(e: &Eleccion, informe: &Path) -> Vec<String> {
    let mut a: Vec<String> = ["--silencioso", "--todos", "--destino"]
        .map(String::from)
        .into();
    a.push(e.destino.display().to_string());
    match e.escritorio {
        Some(true) => a.push("--escritorio".into()),
        Some(false) => a.push("--sin-escritorio".into()),
        None => {}
    }
    if e.sin_accesos {
        a.push("--sin-accesos".into());
    }
    if e.sin_registro {
        a.push("--sin-registro".into());
    }
    if let Some(p) = &sistema::nombres().prueba {
        a.push("--prueba".into());
        a.push(p.clone());
    }
    a.push("--informe".into());
    a.push(informe.display().to_string());
    a
}

/// Instala para todos con este mismo programa como administrador (Windows pregunta), sin
/// ventana propia: va contando en un archivo que se lee para la barra de `avance`. Bloquea.
pub fn instalar_como_administrador(
    e: &Eleccion,
    avance: &Avance,
    ventana: Option<isize>,
) -> Result<ComoAdministrador, String> {
    let informe = std::env::temp_dir().join(format!(
        "axolot-setup-{}-{}.txt",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    ));
    let _ = fs::remove_file(&informe);
    let args = argumentos_elevado(e, &informe);
    let fin = AtomicBool::new(false);
    avance.esperando_permiso.store(true, Ordering::Relaxed);
    let r = std::thread::scope(|s| {
        s.spawn(|| {
            while !fin.load(Ordering::Acquire) {
                if let Ok(texto) = fs::read_to_string(&informe) {
                    avance.esperando_permiso.store(false, Ordering::Relaxed);
                    if let Some(Informe::Avance(paso, m)) = Informe::leer(&texto) {
                        avance.poner(paso, m);
                    }
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        let r = sistema::como_administrador(&args, ventana);
        fin.store(true, Ordering::Release);
        r
    });
    avance.esperando_permiso.store(false, Ordering::Relaxed);
    let texto = fs::read_to_string(&informe).unwrap_or_default();
    let _ = fs::remove_file(&informe);
    let _ = fs::remove_file(informe.with_extension("tmp"));
    match r {
        Ok(None) => Ok(ComoAdministrador::SinPermiso),
        Err(err) => Err(format!("cannot run the installer as administrator: {err}")),
        Ok(Some(codigo)) => match Informe::leer(&texto) {
            Some(Informe::Hecho(en_uso)) if codigo == 0 => Ok(ComoAdministrador::Hecho(en_uso)),
            Some(Informe::Error(detalle)) => Err(detalle),
            _ if codigo == 0 => Ok(ComoAdministrador::Hecho(false)),
            _ => Err(format!(
                "the installer running as administrator exited with {codigo}"
            )),
        },
    }
}

/// Lo que el instalador como administrador escribe en `--informe`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Informe {
    Avance(Paso, u32),
    Hecho(bool),
    Error(String),
}

impl Informe {
    pub fn texto(&self) -> String {
        match self {
            Informe::Avance(p, m) => format!("avance {} {m}", *p as u32),
            Informe::Hecho(en_uso) => format!("hecho {}", u8::from(*en_uso)),
            Informe::Error(e) => format!("error\n{e}"),
        }
    }

    pub fn leer(s: &str) -> Option<Informe> {
        let (cabeza, resto) = s.split_once('\n').unwrap_or((s, ""));
        let mut partes = cabeza.split_whitespace();
        match partes.next()? {
            "avance" => {
                let paso = partes.next()?.parse().ok()?;
                let m = partes.next()?.parse().ok()?;
                Some(Informe::Avance(Paso::de(paso), m))
            }
            "hecho" => Some(Informe::Hecho(partes.next()? == "1")),
            "error" => Some(Informe::Error(resto.to_owned())),
            _ => None,
        }
    }

    /// Lo escribe entero de una vez (en otro archivo y renombrado, así quien lee nunca ve la
    /// mitad).
    pub fn escribir(&self, ruta: &Path) {
        let tmp = ruta.with_extension("tmp");
        if fs::write(&tmp, self.texto()).is_ok() {
            let _ = fs::rename(&tmp, ruta);
        }
    }
}

/// La carpeta a desinstalar y su alcance: `--destino`, la del propio desinstalador si es una
/// instalación, o la registrada.
pub fn a_desinstalar(
    destino: Option<&Path>,
    todos: bool,
    exe: &Path,
) -> Result<(PathBuf, Alcance), String> {
    let pedido = if todos { Alcance::Todos } else { Alcance::Usuario };
    let segun_marca = |d: &Path| {
        if todos || d.join(instalar::MARCA_TODOS).is_file() {
            Alcance::Todos
        } else {
            Alcance::Usuario
        }
    };
    if let Some(d) = destino {
        return Ok((d.to_path_buf(), segun_marca(d)));
    }
    if let Some(padre) = exe.parent().filter(|p| instalar::hay_instalacion(p)) {
        return Ok((padre.to_path_buf(), segun_marca(padre)));
    }
    let registrada = if todos {
        sistema::registrada(Alcance::Todos)
    } else {
        sistema::alguna_registrada()
    };
    if let Some(r) = registrada {
        return Ok((r.carpeta, r.alcance));
    }
    sistema::carpeta_instalacion(pedido)
        .map(|c| (c, pedido))
        .map_err(|e| format!("install folder: {e}"))
}

/// Desinstala de `destino`. Devuelve lo que no se pudo borrar.
pub fn desinstalar_todo(
    destino: &Path,
    alcance: Alcance,
    borrar_datos: bool,
    exe: &Path,
    sin_accesos: bool,
    sin_registro: bool,
) -> Result<Vec<PathBuf>, String> {
    if alcance == Alcance::Todos && !sistema::elevado() {
        return Err("uninstalling for all users needs administrator rights".into());
    }
    // Para todos, los datos son de cada usuario (en su %APPDATA%): no se tocan.
    let borrar_datos = borrar_datos && alcance == Alcance::Usuario;
    let quedan = instalar::desinstalar(destino, borrar_datos, exe)
        .map_err(|e| format!("cannot uninstall from {}: {e}", destino.display()))?;
    if !sin_accesos {
        // Los del instalador y los que crea la app (Jugar PS5, capturadora…).
        for lnk in sistema::accesos_a(destino) {
            sistema::quitar_acceso(&lnk, destino);
        }
    }
    if !sin_registro {
        sistema::quitar_registro(alcance);
        sistema::quitar_arranque(destino);
        sistema::quitar_actualizar_solo();
    }
    if sistema::dentro_de(exe, destino)
        && let Ok(mut b) = BORRAR_AL_SALIR.lock()
    {
        *b = Some((exe.to_path_buf(), destino.to_path_buf()));
    }
    Ok(quedan)
}

/// El desinstalador que quedó dentro de la carpeta: se borra al salir (ver [`al_salir`]).
static BORRAR_AL_SALIR: std::sync::Mutex<Option<(PathBuf, PathBuf)>> = std::sync::Mutex::new(None);

/// Justo antes de terminar el proceso: si se desinstaló desde dentro de la carpeta, un `cmd`
/// oculto borra el desinstalador y la carpeta vacía unos segundos después (cuando este proceso
/// ya no existe; antes, con la ventana de «desinstalado» abierta, no podía).
pub fn al_salir() {
    if let Some((exe, destino)) = BORRAR_AL_SALIR.lock().ok().and_then(|mut b| b.take()) {
        let _ = sistema::borrar_al_salir(&exe, &destino);
    }
}

/// Donde guarda sus datos cada usuario cuando está instalado para todos.
pub const DATOS_DE_CADA_USUARIO: &str = r"%APPDATA%\Axolot";

#[cfg(test)]
mod tests {
    use super::*;

    fn exe(alcance: Alcance, carpeta: &str) -> Registrada {
        Registrada {
            alcance,
            carpeta: PathBuf::from(carpeta),
            version: "1.0.0".into(),
        }
    }

    fn msi(alcance: Alcance, carpeta: Option<&str>) -> ConMsi {
        ConMsi {
            codigo: "{X}".into(),
            alcance,
            carpeta: carpeta.map(PathBuf::from),
            version: "1.1.0".into(),
        }
    }

    #[test]
    fn la_primera_vez_se_elige() {
        let p = planear_con(None, None, false, None).unwrap();
        assert_eq!(p.alcance, Alcance::Usuario);
        assert!(!p.alcance_fijo && !p.destino_fijo && p.anterior.is_none() && p.escritorio);
        let t = planear_con(None, None, true, None).unwrap();
        assert_eq!(t.alcance, Alcance::Todos);
        assert_ne!(p.destino, t.destino);
        assert_eq!(p.destino_para(Alcance::Todos), t.destino);
        let d = planear_con(None, None, false, Some(Path::new(r"C:\Otra"))).unwrap();
        assert!(d.destino_fijo);
        assert_eq!(d.destino_para(Alcance::Todos), Path::new(r"C:\Otra"));
    }

    #[test]
    fn una_actualizacion_va_en_el_mismo_modo_y_carpeta() {
        let todos = Some(exe(Alcance::Todos, r"D:\Apps\Axolot"));
        let p = planear_con(todos, None, false, None).unwrap();
        assert_eq!(p.alcance, Alcance::Todos);
        assert!(p.alcance_fijo && p.destino_fijo);
        assert_eq!(p.destino, Path::new(r"D:\Apps\Axolot"));
        assert_eq!(p.anterior.as_deref(), Some("1.0.0"));
        // Instalado para el usuario: --todos no puede (quedarían dos).
        assert!(planear_con(Some(exe(Alcance::Usuario, r"C:\A")), None, true, None).is_err());
        // Con el .msi: se reemplaza en su carpeta y en su modo.
        let carpeta_msi = r"C:\U\Programs\Axolot\";
        let con_msi = Some(msi(Alcance::Usuario, Some(carpeta_msi)));
        let m = planear_con(None, con_msi, false, None).unwrap();
        assert_eq!(m.alcance, Alcance::Usuario);
        assert_eq!(m.destino, Path::new(carpeta_msi));
        assert!(m.msi.is_some() && m.alcance_fijo);
        assert_eq!(m.anterior.as_deref(), Some("1.1.0"));
        let mt = planear_con(None, Some(msi(Alcance::Todos, None)), true, None).unwrap();
        assert_eq!(mt.alcance, Alcance::Todos);
        assert!(!mt.destino_fijo, "sin carpeta conocida, la de siempre");
    }

    #[test]
    fn argumentos_para_seguir_como_administrador() {
        let e = Eleccion {
            alcance: Alcance::Todos,
            destino: PathBuf::from(r"C:\Program Files\Axolot"),
            escritorio: Some(false),
            sin_accesos: false,
            sin_registro: true,
        };
        let a = argumentos_elevado(&e, Path::new(r"C:\T\i.txt"));
        assert_eq!(
            &a[..4],
            ["--silencioso", "--todos", "--destino", r"C:\Program Files\Axolot"]
        );
        assert!(a.contains(&"--sin-escritorio".to_owned()));
        assert!(a.contains(&"--sin-registro".to_owned()));
        assert!(!a.contains(&"--sin-accesos".to_owned()));
        // En las pruebas va el nombre de prueba (ver sistema::nombres).
        let i = a.iter().position(|x| x == "--prueba").unwrap();
        assert_eq!(a[i + 1], "unidad");
        assert_eq!(&a[a.len() - 2..], ["--informe", r"C:\T\i.txt"]);
    }

    #[test]
    fn el_informe_va_y_vuelve() {
        for i in [
            Informe::Avance(Paso::QuitandoMsi, 0),
            Informe::Avance(Paso::Archivos, 537),
            Informe::Avance(Paso::Accesos, 1000),
            Informe::Hecho(true),
            Informe::Hecho(false),
            Informe::Error("cannot install to C:\\x:\nAccess is denied.".into()),
        ] {
            assert_eq!(Informe::leer(&i.texto()), Some(i.clone()), "{i:?}");
        }
        assert_eq!(Informe::leer(""), None);
        assert_eq!(Informe::leer("avance 1"), None);
        assert_eq!(Informe::leer("otra cosa"), None);
        let dir = std::env::temp_dir().join(format!("axolot-informe-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let ruta = dir.join("i.txt");
        Informe::Avance(Paso::Archivos, 10).escribir(&ruta);
        Informe::Hecho(true).escribir(&ruta);
        let leido = Informe::leer(&fs::read_to_string(&ruta).unwrap());
        assert_eq!(leido, Some(Informe::Hecho(true)));
        assert!(!ruta.with_extension("tmp").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn que_carpeta_se_desinstala() {
        let base =
            std::env::temp_dir().join(format!("axolot-a-desinstalar-{}", std::process::id()));
        let todos = base.join("todos");
        fs::create_dir_all(&todos).unwrap();
        fs::write(todos.join(instalar::MARCA_TODOS), "x").unwrap();
        let yo = base.join("yo");
        fs::create_dir_all(&yo).unwrap();
        let otro = base.join("otro.exe");
        let r = a_desinstalar(Some(&todos), false, &otro).unwrap();
        assert_eq!(r, (todos.clone(), Alcance::Todos));
        let r = a_desinstalar(Some(&yo), false, &otro).unwrap();
        assert_eq!(r, (yo.clone(), Alcance::Usuario));
        assert_eq!(a_desinstalar(Some(&yo), true, &otro).unwrap().1, Alcance::Todos);
        let _ = fs::remove_dir_all(&base);
    }
}
