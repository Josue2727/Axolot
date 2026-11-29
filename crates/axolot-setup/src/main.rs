//! Instalador de Axolot (`axolot-setup.exe`). Instala **solo para mí** (`%LOCALAPPDATA%\Axolot`,
//! sin administrador) o **para todos los usuarios** (`C:\Program Files\Axolot`, Windows pide
//! permiso; cada usuario guarda lo suyo en `%APPDATA%\Axolot`), con accesos en el menú Inicio (y
//! el escritorio si se quiere) y una entrada en «Aplicaciones instaladas»; al actualizar conserva
//! los datos y el modo.
//!
//! ```text
//! axolot-setup.exe                         instalar (con la ventana; --clasico: diálogos)
//! axolot-setup.exe --silencioso [--todos] [--destino DIR] [--escritorio | --sin-escritorio]
//!                  [--sin-accesos] [--sin-registro]
//!                  [--actualizar-solo | --sin-actualizar-solo]   (Axolot se actualiza al abrir)
//!                  [--con-obs]                (también OBS Studio con winget; código 3 si falla)
//! desinstalar.exe --desinstalar [--todos] [--silencioso] [--borrar-datos] [--destino DIR]
//! axolot-setup.exe --empaquetar CARPETA --salida axolot-setup-X.exe   (para la release)
//!                  [--msi axolot-X.msi]       (también el .msi; solo el .msi si no hay --salida)
//!                  [--msi-prueba NOMBRE] [--version-msi X.Y.Z]   (para las pruebas del .msi)
//! --prueba NOMBRE   otro nombre, otra carpeta y otra entrada: no toca Axolot instalado
//! ```
//!
//! `--todos` en silencio necesita una consola de administrador. El paquete va pegado al final
//! del exe (ver [`paquete`]); el desinstalador es este mismo programa sin el paquete. El `.msi`
//! instala lo mismo con Windows Installer (ver [`instalador_msi`]). Si OBS Studio no está,
//! ofrece instalarlo también (ver [`obs`]). Los detalles de los errores van en inglés; el resto,
//! en el idioma de Windows (con las traducciones de Axolot).

#![windows_subsystem = "windows"]

#[cfg(windows)]
mod captura;
#[cfg(windows)]
mod clasico;
#[cfg(windows)]
mod dialogo;
#[cfg(windows)]
mod flujo;
#[cfg(windows)]
mod instalador_msi;
#[cfg(windows)]
mod instalar;
#[cfg(windows)]
mod marca;
#[cfg(windows)]
mod obs;
#[cfg(windows)]
mod paquete;
#[cfg(windows)]
mod sistema;
#[cfg(windows)]
mod ventana;

#[cfg(windows)]
use std::path::{Path, PathBuf};

#[cfg(windows)]
use chiaki_i18n::t;

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Código de Windows para «el usuario dijo que no» (ERROR_CANCELLED).
#[cfg(windows)]
const SIN_PERMISO: i32 = 1223;
/// Extra (plus): la actualización liviana no sirve para esta instalación (falta FFmpeg o SDL3,
/// no son los mismos, o está el `.msi`). No tocó nada: el actualizador baja el instalador
/// completo. El mismo número que `chiaki_plus::actualizar::LIGERO_NO_SIRVE`.
#[cfg(windows)]
const LIGERO_NO_SIRVE: i32 = 4;

#[cfg(windows)]
#[derive(Debug, Default, PartialEq)]
struct Opciones {
    desinstalar: bool,
    silencioso: bool,
    /// Para todos los usuarios.
    todos: bool,
    destino: Option<PathBuf>,
    escritorio: bool,
    sin_escritorio: bool,
    sin_accesos: bool,
    sin_registro: bool,
    borrar_datos: bool,
    con_obs: bool,
    /// «Actualizar automáticamente al abrir» (sin la opción, queda lo que había).
    actualizar_solo: Option<bool>,
    /// Los diálogos de Windows en vez de la ventana.
    clasico: bool,
    /// Nombres de prueba (ver `sistema::Nombres::prueba`).
    prueba: Option<String>,
    /// Lo usa el instalador que se abre como administrador para contar cómo va.
    informe: Option<PathBuf>,
    empaquetar: Option<PathBuf>,
    salida: Option<PathBuf>,
    msi: Option<PathBuf>,
    /// Extra (plus): también la actualización liviana, aquí.
    ligero: Option<PathBuf>,
    /// Extra (plus): lo que la liviana no trae (rutas de la carpeta con '/', separadas por comas).
    reutilizar: Vec<String>,
    /// Arma un `.msi` de prueba (otro nombre y otra clave) que no toca Axolot instalado.
    msi_prueba: Option<String>,
    version_msi: Option<String>,
}

#[cfg(windows)]
fn leer_opciones(args: &[String]) -> Result<Opciones, String> {
    let mut o = Opciones::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut valor = |nombre: &str| {
            it.next()
                .map(PathBuf::from)
                .ok_or_else(|| format!("{nombre} needs a value"))
        };
        match a.as_str() {
            "--desinstalar" | "--uninstall" => o.desinstalar = true,
            "--silencioso" | "--silent" => o.silencioso = true,
            "--todos" | "--all-users" => o.todos = true,
            "--escritorio" | "--desktop" => o.escritorio = true,
            "--sin-escritorio" | "--no-desktop" => o.sin_escritorio = true,
            "--sin-accesos" | "--no-shortcuts" => o.sin_accesos = true,
            "--sin-registro" | "--no-registry" => o.sin_registro = true,
            "--borrar-datos" | "--delete-data" => o.borrar_datos = true,
            "--con-obs" | "--with-obs" => o.con_obs = true,
            "--actualizar-solo" | "--auto-update" => o.actualizar_solo = Some(true),
            "--sin-actualizar-solo" | "--no-auto-update" => o.actualizar_solo = Some(false),
            "--clasico" | "--classic" => o.clasico = true,
            "--destino" | "--dir" => o.destino = Some(valor("--destino")?),
            "--informe" | "--report" => o.informe = Some(valor("--informe")?),
            "--prueba" | "--test" => {
                let p = valor("--prueba")?.to_string_lossy().into_owned();
                if p.is_empty() || !p.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                    return Err("--prueba: use letters, digits and -".into());
                }
                o.prueba = Some(p);
            }
            "--empaquetar" | "--pack" => o.empaquetar = Some(valor("--empaquetar")?),
            "--salida" | "--out" => o.salida = Some(valor("--salida")?),
            "--msi" => o.msi = Some(valor("--msi")?),
            "--ligero" | "--light" => o.ligero = Some(valor("--ligero")?),
            "--reutilizar" | "--reuse" => {
                let lista = valor("--reutilizar")?.to_string_lossy().into_owned();
                let rutas = lista.split(',').map(str::trim).filter(|r| !r.is_empty());
                o.reutilizar.extend(rutas.map(str::to_owned));
            }
            "--msi-prueba" | "--msi-test" => {
                o.msi_prueba = Some(valor("--msi-prueba")?.to_string_lossy().into_owned());
            }
            "--version-msi" | "--msi-version" => {
                o.version_msi = Some(valor("--version-msi")?.to_string_lossy().into_owned());
            }
            otro => return Err(format!("unknown option: {otro}")),
        }
    }
    if o.escritorio && o.sin_escritorio {
        return Err("--escritorio and --sin-escritorio can't go together".into());
    }
    if o.ligero.is_some() != !o.reutilizar.is_empty() {
        return Err("--ligero and --reutilizar go together".into());
    }
    Ok(o)
}

/// En modo consola (silencioso, empaquetar) los mensajes salen por la consola que lo lanzó.
#[cfg(windows)]
fn consola() {
    use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    // SAFETY: sin efectos si ya hay consola o no hay padre con consola.
    let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

#[cfg(windows)]
fn titulo() -> String {
    t!("setup.title", version = VERSION)
}

/// Linux: este instalador es para Windows; en Linux está `packaging/linux/instalar.sh`, el
/// paquete de la distro o Flatpak.
#[cfg(not(windows))]
fn main() {
    eprintln!(
        "axolot-setup {VERSION}: this installer is for Windows; on Linux use \
         packaging/linux/instalar.sh from the source code, your distribution's package or Flatpak"
    );
    std::process::exit(1);
}

#[cfg(windows)]
fn main() {
    chiaki_i18n::usar("auto");
    sistema::iniciar_com();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let o = match leer_opciones(&args) {
        Ok(o) => o,
        Err(e) => {
            consola();
            eprintln!("axolot-setup: {e}");
            std::process::exit(2);
        }
    };
    if let Some(p) = &o.prueba {
        sistema::usar_nombres(sistema::Nombres::prueba(p));
    }
    if o.silencioso || o.empaquetar.is_some() {
        consola();
    }
    let codigo = if let Some(carpeta) = &o.empaquetar {
        empaquetar(carpeta, &o)
    } else if o.desinstalar {
        desinstalar(&o)
    } else {
        instalar(&o)
    };
    flujo::al_salir();
    std::process::exit(codigo);
}

#[cfg(windows)]
fn exe_actual() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| format!("cannot find this program: {e}"))
}

/// `--empaquetar`: el `.exe` (con `--salida` o sin `--msi`) y el `.msi` (con `--msi`).
#[cfg(windows)]
fn empaquetar(carpeta: &Path, o: &Opciones) -> i32 {
    let resultado = (|| {
        if !carpeta.join(instalar::EXE).is_file() {
            return Err(format!("{} has no {}", carpeta.display(), instalar::EXE));
        }
        if let Some(ligero) = &o.ligero {
            let exe = exe_actual()?;
            let pie = paquete::empaquetar_con(&exe, carpeta, ligero, &o.reutilizar)
                .map_err(|e| format!("cannot pack {}: {e}", carpeta.display()))?;
            println!(
                "axolot-setup: light update, {} files ({} reused), {:.1} MB → {:.1} MB in {}",
                pie.archivos,
                o.reutilizar.len(),
                pie.total as f64 / 1e6,
                pie.largo as f64 / 1e6,
                ligero.display()
            );
        }
        if o.salida.is_some() || (o.msi.is_none() && o.ligero.is_none()) {
            let exe = exe_actual()?;
            let salida = o
                .salida
                .clone()
                .unwrap_or_else(|| PathBuf::from(format!("axolot-setup-{VERSION}.exe")));
            let pie = paquete::empaquetar(&exe, carpeta, &salida)
                .map_err(|e| format!("cannot pack {}: {e}", carpeta.display()))?;
            println!(
                "axolot-setup: {} files, {:.1} MB → {:.1} MB in {}",
                pie.archivos,
                pie.total as f64 / 1e6,
                pie.largo as f64 / 1e6,
                salida.display()
            );
        }
        if let Some(msi) = &o.msi {
            let identidad = match &o.msi_prueba {
                Some(n) => instalador_msi::Identidad::prueba(n),
                None => instalador_msi::Identidad::axolot(),
            };
            let version = o.version_msi.as_deref().unwrap_or(VERSION);
            let r = instalador_msi::armar(carpeta, msi, &identidad, version)
                .map_err(|e| format!("cannot build {}: {e}", msi.display()))?;
            println!(
                "axolot-setup: {} files, {:.1} MB → {:.1} MB in {} (product {})",
                r.archivos,
                r.bytes as f64 / 1e6,
                r.largo as f64 / 1e6,
                msi.display(),
                r.codigo_producto
            );
        }
        Ok(())
    })();
    match resultado {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("axolot-setup: {e}");
            1
        }
    }
}

/// ¿La ventana? No con `--clasico` ni con un lector de pantalla (los diálogos de Windows se
/// leen bien; la ventana, no).
#[cfg(windows)]
fn con_ventana(o: &Opciones) -> bool {
    !o.clasico && !sistema::lector_de_pantalla()
}

#[cfg(windows)]
fn instalar(o: &Opciones) -> i32 {
    let exe = match exe_actual() {
        Ok(e) => e,
        Err(e) => return fallo(o, t!("setup.failed_heading"), &e),
    };
    let plan = match flujo::planear(o.todos, o.destino.as_deref()) {
        Ok(p) => p,
        Err(e) => {
            if let Some(i) = &o.informe {
                flujo::Informe::Error(e.clone()).escribir(i);
            }
            return fallo(o, t!("setup.failed_heading"), &e);
        }
    };
    // Extra (plus): la actualización liviana, antes de tocar nada (ni quitar el `.msi`, que se
    // lleva FFmpeg y SDL3). Si no se puede leer el paquete, lo dice la instalación de siempre.
    let falta = instalar::falta_para_el_ligero(&exe, &plan.destino).ok().flatten();
    let falta = falta.or_else(|| {
        let ligero = paquete::reutilizables(&exe).is_ok_and(|r| !r.is_empty());
        (ligero && plan.msi.is_some()).then(|| "Axolot is installed with the .msi".to_owned())
    });
    if let Some(falta) = falta {
        let detalle = format!("this light update needs the full installer: {falta}");
        if let Some(i) = &o.informe {
            flujo::Informe::Error(detalle.clone()).escribir(i);
        }
        fallo(o, t!("setup.failed_heading"), &detalle);
        return LIGERO_NO_SIRVE;
    }
    if o.silencioso {
        return instalar_en_silencio(&exe, plan, o);
    }
    if con_ventana(o) {
        let modo = ventana::Modo::Instalar {
            exe: exe.clone(),
            plan: plan.clone(),
            sin_accesos: o.sin_accesos,
            sin_registro: o.sin_registro,
        };
        if let Some(codigo) = ventana::ejecutar(modo) {
            return codigo;
        }
    }
    clasico::instalar(&exe, plan, o.sin_accesos, o.sin_registro)
}

/// `--silencioso`: sin ventanas. Con `--informe` (el instalador como administrador) va
/// escribiendo cómo va para la ventana que lo lanzó.
#[cfg(windows)]
fn instalar_en_silencio(exe: &Path, plan: flujo::Plan, o: &Opciones) -> i32 {
    use std::sync::atomic::{AtomicBool, Ordering};
    // Sin --escritorio ni --sin-escritorio no se toca el del escritorio (una actualización no
    // lo borra).
    let escritorio = if o.escritorio {
        Some(true)
    } else if o.sin_escritorio {
        Some(false)
    } else {
        None
    };
    let e = flujo::Eleccion {
        alcance: plan.alcance,
        destino: plan.destino.clone(),
        escritorio,
        sin_accesos: o.sin_accesos,
        sin_registro: o.sin_registro,
    };
    let avance = flujo::Avance::default();
    let r = match &o.informe {
        None => flujo::instalar_todo(exe, &e, plan.msi.as_ref(), &avance),
        Some(informe) => {
            let fin = AtomicBool::new(false);
            let r = std::thread::scope(|s| {
                s.spawn(|| {
                    while !fin.load(Ordering::Acquire) {
                        flujo::Informe::Avance(avance.paso(), avance.milesimas()).escribir(informe);
                        std::thread::sleep(std::time::Duration::from_millis(150));
                    }
                });
                let r = flujo::instalar_todo(exe, &e, plan.msi.as_ref(), &avance);
                fin.store(true, Ordering::Release);
                r
            });
            match &r {
                Ok(en_uso) => flujo::Informe::Hecho(*en_uso),
                Err(err) => flujo::Informe::Error(err.clone()),
            }
            .escribir(informe);
            r
        }
    };
    match r {
        Ok(en_uso) => {
            if let Some(si) = o.actualizar_solo.filter(|_| !o.sin_registro)
                && let Err(e) = sistema::dejar_actualizar_solo(si)
            {
                eprintln!("axolot-setup: could not save the auto-update choice: {e}");
            }
            println!(
                "axolot-setup: Axolot {VERSION} installed {} in {}{}",
                match e.alcance {
                    sistema::Alcance::Usuario => "for the current user",
                    sistema::Alcance::Todos => "for all users",
                },
                e.destino.display(),
                if en_uso {
                    " (restart Axolot to use it)"
                } else {
                    ""
                }
            );
            if !o.con_obs {
                0
            } else if obs::instalado() {
                println!("axolot-setup: OBS Studio is already installed");
                0
            } else {
                match obs::instalar() {
                    Ok(()) => {
                        println!("axolot-setup: OBS Studio installed");
                        0
                    }
                    Err(e) => {
                        eprintln!("axolot-setup: OBS Studio was not installed: {e}");
                        3
                    }
                }
            }
        }
        Err(err) => fallo(o, "", &err),
    }
}

/// Error: diálogo (o consola en modo silencioso). Devuelve el código de salida.
#[cfg(windows)]
fn fallo(o: &Opciones, encabezado: &str, detalle: &str) -> i32 {
    if o.silencioso || o.empaquetar.is_some() {
        eprintln!("axolot-setup: {detalle}");
        1
    } else {
        clasico::fallo(encabezado, detalle)
    }
}

#[cfg(windows)]
fn desinstalar(o: &Opciones) -> i32 {
    let exe = match exe_actual() {
        Ok(e) => e,
        Err(e) => return fallo(o, t!("setup.uninstall_failed_heading"), &e),
    };
    let (destino, alcance) = match flujo::a_desinstalar(o.destino.as_deref(), o.todos, &exe) {
        Ok(d) => d,
        Err(e) => return fallo(o, t!("setup.uninstall_failed_heading"), &e),
    };
    if !instalar::hay_instalacion(&destino) {
        let e = format!("no Axolot installation in {}", destino.display());
        return fallo(o, t!("setup.uninstall_failed_heading"), &e);
    }
    if o.silencioso {
        if instalar::axolot_abierto(&destino) {
            eprintln!(
                "axolot-setup: Axolot is running from {}; close it first",
                destino.display()
            );
            return 1;
        }
        return match flujo::desinstalar_todo(
            &destino,
            alcance,
            o.borrar_datos,
            &exe,
            o.sin_accesos,
            o.sin_registro,
        ) {
            Ok(quedan) => {
                for q in &quedan {
                    eprintln!("axolot-setup: could not delete {}", q.display());
                }
                println!("axolot-setup: Axolot uninstalled from {}", destino.display());
                i32::from(!quedan.is_empty())
            }
            Err(e) => fallo(o, "", &e),
        };
    }
    // Para todos: todo el desinstalador como administrador (Windows pregunta antes de abrirlo).
    if alcance == sistema::Alcance::Todos && !sistema::elevado() {
        let mut args: Vec<String> = ["--desinstalar", "--todos", "--destino"]
            .map(String::from)
            .into();
        args.push(destino.display().to_string());
        for (si, opcion) in [
            (o.sin_accesos, "--sin-accesos"),
            (o.sin_registro, "--sin-registro"),
            (o.clasico, "--clasico"),
        ] {
            if si {
                args.push(opcion.into());
            }
        }
        if let Some(p) = &o.prueba {
            args.push("--prueba".into());
            args.push(p.clone());
        }
        return match sistema::como_administrador(&args, None) {
            Ok(Some(codigo)) => codigo as i32,
            Ok(None) => SIN_PERMISO,
            Err(e) => fallo(
                o,
                t!("setup.uninstall_failed_heading"),
                &format!("cannot run the uninstaller as administrator: {e}"),
            ),
        };
    }
    if con_ventana(o) {
        let modo = ventana::Modo::Desinstalar {
            exe: exe.clone(),
            destino: destino.clone(),
            alcance,
            sin_accesos: o.sin_accesos,
            sin_registro: o.sin_registro,
        };
        if let Some(codigo) = ventana::ejecutar(modo) {
            return codigo;
        }
    }
    clasico::desinstalar(&exe, &destino, alcance, o.sin_accesos, o.sin_registro)
}

#[cfg(all(windows, test))]
mod tests {
    use super::*;

    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn opciones() {
        assert_eq!(leer_opciones(&[]).unwrap(), Opciones::default());
        let o = leer_opciones(&args("--silencioso --destino C:\\x --sin-registro")).unwrap();
        assert!(o.silencioso && o.sin_registro && !o.desinstalar && !o.todos);
        assert_eq!(o.destino.as_deref(), Some(Path::new("C:\\x")));
        let o = leer_opciones(&args("--desinstalar --borrar-datos --todos")).unwrap();
        assert!(o.desinstalar && o.borrar_datos && o.todos);
        let o = leer_opciones(&args("--silencioso --con-obs --sin-escritorio --clasico")).unwrap();
        assert!(o.silencioso && o.con_obs && o.sin_escritorio && o.clasico);
        let o = leer_opciones(&args("--prueba qa-1 --informe C:\\t\\i.txt")).unwrap();
        assert_eq!(o.prueba.as_deref(), Some("qa-1"));
        assert_eq!(o.informe.as_deref(), Some(Path::new("C:\\t\\i.txt")));
        let o = leer_opciones(&args(
            "--empaquetar p --msi a.msi --msi-prueba x --version-msi 9.0.1",
        ))
        .unwrap();
        assert_eq!(o.msi.as_deref(), Some(Path::new("a.msi")));
        assert_eq!(o.msi_prueba.as_deref(), Some("x"));
        assert_eq!(o.version_msi.as_deref(), Some("9.0.1"));
        // Extra (plus): la actualización liviana.
        let o = leer_opciones(&args(
            "--empaquetar p --salida a.exe --ligero l.exe --reutilizar a.dll,b/c.dll",
        ))
        .unwrap();
        assert_eq!(o.ligero.as_deref(), Some(Path::new("l.exe")));
        assert_eq!(o.reutilizar, ["a.dll", "b/c.dll"]);
        assert!(leer_opciones(&args("--empaquetar p --ligero l.exe")).is_err());
        assert!(leer_opciones(&args("--empaquetar p --reutilizar a.dll")).is_err());
        assert!(leer_opciones(&args("--msi")).is_err());
        assert!(leer_opciones(&args("--destino")).is_err());
        assert!(leer_opciones(&args("--rara")).is_err());
        assert!(leer_opciones(&args("--escritorio --sin-escritorio")).is_err());
        // El nombre de prueba va en carpetas y claves del registro: solo letras, números y -.
        assert!(leer_opciones(&args("--prueba a\\b")).is_err());
        assert!(leer_opciones(&args("--prueba ..")).is_err());
    }

    #[test]
    fn textos_del_instalador() {
        // Todas las claves existen en todos los idiomas (si no, saldría la clave).
        for idioma in ["en", "es-419", "de", "fr", "ja", "pt-BR", "zh-CN"] {
            chiaki_i18n::usar(idioma);
            for clave in [
                t!("setup.install_heading"),
                t!("setup.uninstall"),
                t!("setup.shortcut"),
                t!("setup.install_with_obs"),
                t!("setup.obs_download"),
                t!("setup.scope_heading"),
                t!("setup.scope_me"),
                t!("setup.scope_all"),
                t!("setup.no_permission_heading"),
                t!("setup.no_permission_body"),
                t!("setup.waiting_permission"),
                t!("common.cancel"),
                t!("msi.installed_for_me"),
                t!("msi.installed_for_all"),
            ] {
                assert!(
                    !clave.starts_with("setup.") && !clave.starts_with("msi."),
                    "{idioma}: {clave}"
                );
            }
            assert!(titulo().contains(VERSION));
        }
    }
}
