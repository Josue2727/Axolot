//! Instalador de Axolot (`axolot-setup.exe`). Instala para el usuario actual en
//! `%LOCALAPPDATA%\Axolot` sin pedir administrador, con accesos en el menú Inicio (y el escritorio
//! si se quiere) y una entrada en «Aplicaciones instaladas»; al actualizar conserva `data/`.
//!
//! ```text
//! axolot-setup.exe                         instalar (con diálogos)
//! axolot-setup.exe --silencioso [--destino DIR] [--escritorio] [--sin-accesos] [--sin-registro]
//!                  [--con-obs]                (también OBS Studio con winget; código 3 si falla)
//! desinstalar.exe --desinstalar [--silencioso] [--borrar-datos] [--destino DIR]
//! axolot-setup.exe --empaquetar CARPETA --salida axolot-setup-X.exe   (para la release)
//! ```
//!
//! El paquete va pegado al final del exe (ver [`paquete`]); el desinstalador es este mismo
//! programa sin el paquete. Si OBS Studio no está, ofrece instalarlo también (ver [`obs`]). Los
//! detalles de los errores van en inglés; el resto, en el idioma de Windows (con las traducciones
//! de Axolot).

#![windows_subsystem = "windows"]

#[cfg(windows)]
mod dialogo;
#[cfg(windows)]
mod instalar;
#[cfg(windows)]
mod obs;
#[cfg(windows)]
mod paquete;
#[cfg(windows)]
mod sistema;

#[cfg(windows)]
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::sync::atomic::Ordering;

#[cfg(windows)]
use chiaki_i18n::t;
#[cfg(windows)]
use dialogo::{Dialogo, Icono};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::IDCANCEL;

const VERSION: &str = env!("CARGO_PKG_VERSION");
#[cfg(windows)]
const BOTON_SI: i32 = 100;
#[cfg(windows)]
const BOTON_ABRIR: i32 = 101;
#[cfg(windows)]
const BOTON_CON_OBS: i32 = 102;
#[cfg(windows)]
const BOTON_DESCARGA: i32 = 103;

#[cfg(windows)]
#[derive(Debug, Default, PartialEq)]
struct Opciones {
    desinstalar: bool,
    silencioso: bool,
    destino: Option<PathBuf>,
    escritorio: bool,
    sin_accesos: bool,
    sin_registro: bool,
    borrar_datos: bool,
    con_obs: bool,
    empaquetar: Option<PathBuf>,
    salida: Option<PathBuf>,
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
            "--escritorio" | "--desktop" => o.escritorio = true,
            "--sin-accesos" | "--no-shortcuts" => o.sin_accesos = true,
            "--sin-registro" | "--no-registry" => o.sin_registro = true,
            "--borrar-datos" | "--delete-data" => o.borrar_datos = true,
            "--con-obs" | "--with-obs" => o.con_obs = true,
            "--destino" | "--dir" => o.destino = Some(valor("--destino")?),
            "--empaquetar" | "--pack" => o.empaquetar = Some(valor("--empaquetar")?),
            "--salida" | "--out" => o.salida = Some(valor("--salida")?),
            otro => return Err(format!("unknown option: {otro}")),
        }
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

/// Linux: no hay instalador; Axolot se instala con el paquete de la distro o con Flatpak
/// (ver `packaging/linux`).
#[cfg(not(windows))]
fn main() {
    eprintln!(
        "axolot-setup {VERSION}: this installer is for Windows; on Linux install Axolot with \
         your distribution's package or Flatpak"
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
    let codigo = if let Some(carpeta) = &o.empaquetar {
        consola();
        empaquetar(carpeta, o.salida.as_deref())
    } else if o.desinstalar {
        if o.silencioso {
            consola();
        }
        desinstalar(&o)
    } else {
        if o.silencioso {
            consola();
        }
        instalar(&o)
    };
    std::process::exit(codigo);
}

#[cfg(windows)]
fn exe_actual() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| format!("cannot find this program: {e}"))
}

#[cfg(windows)]
fn empaquetar(carpeta: &Path, salida: Option<&Path>) -> i32 {
    let resultado = (|| {
        let exe = exe_actual()?;
        if !carpeta.join(instalar::EXE).is_file() {
            return Err(format!("{} has no {}", carpeta.display(), instalar::EXE));
        }
        let salida = salida
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from(format!("axolot-setup-{VERSION}.exe")));
        let pie = paquete::empaquetar(&exe, carpeta, &salida)
            .map_err(|e| format!("cannot pack {}: {e}", carpeta.display()))?;
        Ok((salida, pie))
    })();
    match resultado {
        Ok((salida, pie)) => {
            println!(
                "axolot-setup: {} files, {:.1} MB → {:.1} MB in {}",
                pie.archivos,
                pie.total as f64 / 1e6,
                pie.largo as f64 / 1e6,
                salida.display()
            );
            0
        }
        Err(e) => {
            eprintln!("axolot-setup: {e}");
            1
        }
    }
}

/// Instalación completa: archivos, accesos y registro. Devuelve si algo estaba en uso.
#[cfg(windows)]
fn instalar_todo(
    exe: &Path,
    destino: &Path,
    o: &Opciones,
    // Acceso del escritorio: crear, quitar o (None) dejar el que haya.
    escritorio: Option<bool>,
    avance: Option<&dialogo::Avance>,
) -> Result<bool, String> {
    let total = paquete::pie_de(exe)
        .map_err(|e| format!("cannot read this installer: {e}"))?
        .ok_or("this installer has no package inside (build it with --empaquetar)")?
        .total
        .max(1);
    let hecho = instalar::instalar(exe, destino, |n| {
        if let Some(a) = avance {
            a.milesimas
                .store((n.saturating_mul(1000) / total) as u32, Ordering::Relaxed);
        }
    })
    .map_err(|e| format!("cannot install to {}: {e}", destino.display()))?;
    if !o.sin_accesos {
        let app = destino.join(instalar::EXE);
        let inicio = sistema::acceso_inicio().map_err(|e| format!("Start menu: {e}"))?;
        sistema::crear_acceso(&inicio, &app, t!("setup.shortcut"))
            .map_err(|e| format!("Start menu shortcut: {e}"))?;
        let lnk = sistema::acceso_escritorio().map_err(|e| format!("Desktop: {e}"))?;
        match escritorio {
            Some(true) => sistema::crear_acceso(&lnk, &app, t!("setup.shortcut"))
                .map_err(|e| format!("desktop shortcut: {e}"))?,
            Some(false) => sistema::quitar_acceso(&lnk, destino),
            None => {}
        }
    }
    if !o.sin_registro {
        sistema::registrar(sistema::CLAVE_DESINSTALAR, destino, hecho.bytes)
            .map_err(|e| format!("Installed apps entry: {e}"))?;
    }
    Ok(hecho.en_uso)
}

#[cfg(windows)]
fn instalar(o: &Opciones) -> i32 {
    let exe = match exe_actual() {
        Ok(e) => e,
        Err(e) => return fallo(o, t!("setup.failed_heading"), &e),
    };
    let destino = match o
        .destino
        .clone()
        .map(Ok)
        .unwrap_or_else(sistema::carpeta_instalacion)
    {
        Ok(d) => d,
        Err(e) => {
            return fallo(
                o,
                t!("setup.failed_heading"),
                &format!("install folder: {e}"),
            );
        }
    };
    if o.silencioso {
        // Sin --escritorio no se toca el del escritorio (una actualización no lo borra).
        let escritorio = o.escritorio.then_some(true);
        return match instalar_todo(&exe, &destino, o, escritorio, None) {
            Ok(en_uso) => {
                println!(
                    "axolot-setup: Axolot {VERSION} installed in {}{}",
                    destino.display(),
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
            Err(e) => fallo(o, "", &e),
        };
    }

    // ¿Escritorio? Sí la primera vez; al actualizar, lo que ya hubiera.
    let ya = instalar::hay_instalacion(&destino);
    let con_escritorio = !ya
        || sistema::acceso_escritorio()
            .map(|l| l.exists())
            .unwrap_or(false);
    let titulo = titulo();
    let carpeta = destino.display().to_string();
    // Sin OBS: dos enlaces grandes, «Instalar Axolot» y «Instalar Axolot y OBS Studio».
    let ofrecer_obs = !obs::instalado();
    let con_obs_texto = format!(
        "{}\n{}",
        t!("setup.install_with_obs"),
        t!("setup.install_with_obs_note")
    );
    let con_obs_botones = [
        (BOTON_SI, t!("setup.install_only")),
        (BOTON_CON_OBS, con_obs_texto.as_str()),
    ];
    let solo_boton = [(BOTON_SI, t!("setup.install"))];
    let r = dialogo::mostrar(&Dialogo {
        titulo: &titulo,
        encabezado: t!("setup.install_heading"),
        cuerpo: &t!("setup.install_body", folder = carpeta),
        icono: Icono::App,
        botones: if ofrecer_obs {
            &con_obs_botones
        } else {
            &solo_boton
        },
        enlaces: ofrecer_obs,
        cancelar: true,
        por_defecto: BOTON_SI,
        casilla: Some((t!("setup.desktop"), con_escritorio)),
    });
    if r.boton != BOTON_SI && r.boton != BOTON_CON_OBS {
        return 1;
    }
    let con_obs = r.boton == BOTON_CON_OBS;
    let escritorio = r.casilla;
    let (exe2, destino2) = (exe.clone(), destino.clone());
    let opciones = Opciones {
        sin_accesos: o.sin_accesos,
        sin_registro: o.sin_registro,
        ..Opciones::default()
    };
    let resultado = dialogo::con_avance(
        &titulo,
        t!("setup.installing_heading"),
        &t!("setup.installing_body", folder = carpeta),
        false,
        move |a| instalar_todo(&exe2, &destino2, &opciones, Some(escritorio), Some(a)),
    );
    match resultado {
        Ok(en_uso) => {
            let obs_listo = con_obs && instalar_obs(&titulo);
            let mut cuerpo = if escritorio && !o.sin_accesos {
                t!("setup.done_body_desktop").to_owned()
            } else {
                t!("setup.done_body").to_owned()
            };
            if obs_listo {
                cuerpo.push_str("\n\n");
                cuerpo.push_str(t!("setup.obs_done"));
            }
            if en_uso {
                cuerpo.push_str("\n\n");
                cuerpo.push_str(t!("setup.was_open"));
            }
            let r = dialogo::mostrar(&Dialogo {
                titulo: &titulo,
                encabezado: t!("setup.done_heading"),
                cuerpo: &cuerpo,
                icono: Icono::App,
                botones: &[
                    (BOTON_ABRIR, t!("setup.open")),
                    (IDCANCEL.0, t!("setup.close")),
                ],
                enlaces: false,
                cancelar: false,
                por_defecto: BOTON_ABRIR,
                casilla: None,
            });
            if r.boton == BOTON_ABRIR && !en_uso {
                let _ = sistema::abrir_axolot(&destino);
            }
            0
        }
        Err(e) => fallo(o, t!("setup.failed_heading"), &e),
    }
}

/// Instala OBS Studio con su diálogo de espera. Si no se puede, lo explica y ofrece la página
/// oficial. Devuelve si quedó instalado.
#[cfg(windows)]
fn instalar_obs(titulo: &str) -> bool {
    let r = dialogo::con_avance(
        titulo,
        t!("setup.installing_obs_heading"),
        t!("setup.installing_obs_body"),
        true,
        |_| obs::instalar(),
    );
    let Err(detalle) = r else {
        return true;
    };
    let r = dialogo::mostrar(&Dialogo {
        titulo,
        encabezado: t!("setup.obs_failed_heading"),
        cuerpo: &t!("setup.obs_failed_body", detail = detalle),
        icono: Icono::Aviso,
        botones: &[
            (BOTON_DESCARGA, t!("setup.obs_download")),
            (IDCANCEL.0, t!("setup.obs_skip")),
        ],
        enlaces: false,
        cancelar: false,
        por_defecto: BOTON_DESCARGA,
        casilla: None,
    });
    if r.boton == BOTON_DESCARGA {
        obs::abrir_descarga();
    }
    false
}

/// Error: diálogo (o consola en modo silencioso). Devuelve el código de salida.
#[cfg(windows)]
fn fallo(o: &Opciones, encabezado: &str, detalle: &str) -> i32 {
    if o.silencioso || o.empaquetar.is_some() {
        eprintln!("axolot-setup: {detalle}");
    } else {
        dialogo::avisar(
            &titulo(),
            encabezado,
            detalle,
            Icono::Error,
            t!("setup.close"),
        );
    }
    1
}

/// Carpeta a desinstalar: `--destino`, la del propio desinstalador si es una instalación, o la
/// de siempre.
#[cfg(windows)]
fn carpeta_a_desinstalar(o: &Opciones, exe: &Path) -> Result<PathBuf, String> {
    if let Some(d) = &o.destino {
        return Ok(d.clone());
    }
    if let Some(padre) = exe.parent().filter(|p| instalar::hay_instalacion(p)) {
        return Ok(padre.to_path_buf());
    }
    sistema::carpeta_instalacion().map_err(|e| format!("install folder: {e}"))
}

#[cfg(windows)]
fn desinstalar(o: &Opciones) -> i32 {
    let exe = match exe_actual() {
        Ok(e) => e,
        Err(e) => return fallo(o, t!("setup.uninstall_failed_heading"), &e),
    };
    let destino = match carpeta_a_desinstalar(o, &exe) {
        Ok(d) => d,
        Err(e) => return fallo(o, t!("setup.uninstall_failed_heading"), &e),
    };
    if !instalar::hay_instalacion(&destino) {
        let e = format!("no Axolot installation in {}", destino.display());
        return fallo(o, t!("setup.uninstall_failed_heading"), &e);
    }
    let titulo = titulo();
    let carpeta = destino.display().to_string();
    let mut borrar_datos = o.borrar_datos;
    if !o.silencioso {
        let r = dialogo::mostrar(&Dialogo {
            titulo: &titulo,
            encabezado: t!("setup.uninstall_heading"),
            cuerpo: &t!("setup.uninstall_body", folder = carpeta),
            icono: Icono::Aviso,
            botones: &[(BOTON_SI, t!("setup.uninstall"))],
            enlaces: false,
            cancelar: true,
            por_defecto: IDCANCEL.0,
            casilla: Some((t!("setup.delete_data"), borrar_datos)),
        });
        if r.boton != BOTON_SI {
            return 1;
        }
        borrar_datos = r.casilla;
    }
    while instalar::axolot_abierto(&destino) {
        if o.silencioso {
            eprintln!("axolot-setup: Axolot is running from {carpeta}; close it first");
            return 1;
        }
        let r = dialogo::mostrar(&Dialogo {
            titulo: &titulo,
            encabezado: t!("setup.close_axolot_heading"),
            cuerpo: t!("setup.close_axolot_body"),
            icono: Icono::Aviso,
            botones: &[(BOTON_SI, t!("setup.retry"))],
            enlaces: false,
            cancelar: true,
            por_defecto: BOTON_SI,
            casilla: None,
        });
        if r.boton != BOTON_SI {
            return 1;
        }
    }

    let quedan = match instalar::desinstalar(&destino, borrar_datos, &exe) {
        Ok(q) => q,
        Err(e) => {
            let e = format!("cannot uninstall from {carpeta}: {e}");
            return fallo(o, t!("setup.uninstall_failed_heading"), &e);
        }
    };
    if !o.sin_accesos {
        // Los del instalador y los que crea la app (Jugar PS5, capturadora…).
        for lnk in sistema::accesos_a(&destino) {
            sistema::quitar_acceso(&lnk, &destino);
        }
    }
    if !o.sin_registro {
        sistema::quitar_registro(sistema::CLAVE_DESINSTALAR);
        sistema::quitar_arranque(&destino);
    }
    if sistema::dentro_de(&exe, &destino) {
        let _ = sistema::borrar_al_salir(&exe, &destino);
    }

    if o.silencioso {
        for q in &quedan {
            eprintln!("axolot-setup: could not delete {}", q.display());
        }
        println!("axolot-setup: Axolot uninstalled from {carpeta}");
        return if quedan.is_empty() { 0 } else { 1 };
    }
    if quedan.is_empty() {
        let cuerpo = if borrar_datos {
            t!("setup.uninstalled_all").to_owned()
        } else {
            t!("setup.uninstalled_kept", folder = carpeta)
        };
        dialogo::avisar(
            &titulo,
            t!("setup.uninstalled_heading"),
            &cuerpo,
            Icono::Info,
            t!("setup.close"),
        );
        0
    } else {
        let lista: Vec<String> = quedan.iter().map(|q| q.display().to_string()).collect();
        let detalle = format!("could not delete:\n{}", lista.join("\n"));
        fallo(o, t!("setup.uninstall_failed_heading"), &detalle)
    }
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
        assert!(o.silencioso && o.sin_registro && !o.desinstalar);
        assert_eq!(o.destino.as_deref(), Some(Path::new("C:\\x")));
        let o = leer_opciones(&args("--desinstalar --borrar-datos")).unwrap();
        assert!(o.desinstalar && o.borrar_datos);
        let o = leer_opciones(&args("--silencioso --con-obs")).unwrap();
        assert!(o.silencioso && o.con_obs);
        assert!(leer_opciones(&args("--destino")).is_err());
        assert!(leer_opciones(&args("--rara")).is_err());
    }

    #[test]
    fn textos_del_instalador() {
        // Todas las claves existen en inglés y en español (si no, saldría la clave).
        for idioma in ["en", "es-419"] {
            chiaki_i18n::usar(idioma);
            for clave in [
                t!("setup.install_heading"),
                t!("setup.uninstall"),
                t!("setup.shortcut"),
                t!("setup.install_with_obs"),
                t!("setup.obs_download"),
            ] {
                assert!(!clave.starts_with("setup."), "{idioma}: {clave}");
            }
            assert!(titulo().contains(VERSION));
        }
    }
}
