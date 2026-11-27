//! Lo que toca Windows fuera de la carpeta: accesos directos, la entrada de «Aplicaciones
//! instaladas» (HKCU, sin administrador), el arranque con Windows de la cámara virtual y el
//! borrado del desinstalador al salir.

use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, IPersistFile, STGM_READ,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_LocalAppData, FOLDERID_Programs, IShellLinkW, KNOWN_FOLDER_FLAG,
    SHGetKnownFolderPath, ShellLink,
};
use windows::core::{GUID, HSTRING, Interface, PCWSTR};

use crate::instalar;

/// Clave de «Aplicaciones instaladas» (por usuario).
pub const CLAVE_DESINSTALAR: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Axolot";
/// Arranque con Windows de la cámara virtual (ver `chiaki-virtualcam`).
const CLAVE_ARRANQUE: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALOR_ARRANQUE: &str = "Chiaki Virtual Camera";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// COM para este hilo (accesos directos y diálogos).
pub fn iniciar_com() {
    // SAFETY: una vez al empezar, en el hilo principal.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
}

fn carpeta(id: &GUID) -> io::Result<PathBuf> {
    // SAFETY: Windows devuelve una cadena que hay que liberar con CoTaskMemFree.
    unsafe {
        let p = SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None).map_err(io::Error::other)?;
        let ruta = p.to_string().map_err(io::Error::other);
        CoTaskMemFree(Some(p.0 as *const _));
        Ok(PathBuf::from(ruta?))
    }
}

/// `%LOCALAPPDATA%\Axolot`: donde se instala (por usuario, sin administrador).
pub fn carpeta_instalacion() -> io::Result<PathBuf> {
    Ok(carpeta(&FOLDERID_LocalAppData)?.join("Axolot"))
}

/// Acceso del menú Inicio.
pub fn acceso_inicio() -> io::Result<PathBuf> {
    Ok(carpeta(&FOLDERID_Programs)?.join("Axolot.lnk"))
}

/// Acceso del escritorio.
pub fn acceso_escritorio() -> io::Result<PathBuf> {
    Ok(carpeta(&FOLDERID_Desktop)?.join("Axolot.lnk"))
}

/// Crea (o rehace) un acceso directo a `exe`.
pub fn crear_acceso(lnk: &Path, exe: &Path, descripcion: &str) -> io::Result<()> {
    let carpeta_exe = exe.parent().unwrap_or(Path::new("."));
    // SAFETY: objetos COM creados y usados en este hilo.
    unsafe {
        let enlace: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(io::Error::other)?;
        enlace
            .SetPath(&HSTRING::from(exe.as_os_str()))
            .map_err(io::Error::other)?;
        enlace
            .SetWorkingDirectory(&HSTRING::from(carpeta_exe.as_os_str()))
            .map_err(io::Error::other)?;
        enlace
            .SetIconLocation(&HSTRING::from(exe.as_os_str()), 0)
            .map_err(io::Error::other)?;
        enlace
            .SetDescription(&HSTRING::from(descripcion))
            .map_err(io::Error::other)?;
        if let Some(padre) = lnk.parent() {
            std::fs::create_dir_all(padre)?;
        }
        let archivo: IPersistFile = enlace.cast().map_err(io::Error::other)?;
        archivo
            .Save(&HSTRING::from(lnk.as_os_str()), true)
            .map_err(io::Error::other)
    }
}

/// A dónde apunta un acceso directo.
pub fn destino_de_acceso(lnk: &Path) -> Option<PathBuf> {
    // SAFETY: objetos COM creados y usados en este hilo; búfer local.
    unsafe {
        let enlace: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let archivo: IPersistFile = enlace.cast().ok()?;
        archivo
            .Load(&HSTRING::from(lnk.as_os_str()), STGM_READ)
            .ok()?;
        let mut buf = [0u16; 1024];
        enlace.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
        let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(PathBuf::from(String::from_utf16_lossy(&buf[..n])))
    }
}

/// ¿`ruta` está dentro de `carpeta`? (sin distinguir mayúsculas, como Windows).
pub fn dentro_de(ruta: &Path, carpeta: &Path) -> bool {
    let a = ruta.to_string_lossy().to_lowercase();
    let b = carpeta.to_string_lossy().to_lowercase();
    let b = b.trim_end_matches('\\');
    a.starts_with(b) && a[b.len()..].starts_with('\\')
}

/// Borra un acceso directo si apunta a la instalación de `carpeta`.
pub fn quitar_acceso(lnk: &Path, carpeta: &Path) {
    if lnk.exists() && destino_de_acceso(lnk).is_some_and(|d| dentro_de(&d, carpeta)) {
        let _ = std::fs::remove_file(lnk);
    }
}

/// Accesos `.lnk` del escritorio y del menú Inicio (con subcarpetas) que apuntan a
/// `instalacion`: los del instalador y los que crea la propia app.
pub fn accesos_a(instalacion: &Path) -> Vec<PathBuf> {
    fn buscar(dir: &Path, hondo: u8, instalacion: &Path, sale: &mut Vec<PathBuf>) {
        let Ok(leer) = std::fs::read_dir(dir) else {
            return;
        };
        for e in leer.flatten() {
            let p = e.path();
            let Ok(tipo) = e.file_type() else { continue };
            if tipo.is_dir() && hondo > 0 {
                buscar(&p, hondo - 1, instalacion, sale);
            } else if tipo.is_file()
                && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk"))
                && destino_de_acceso(&p).is_some_and(|d| dentro_de(&d, instalacion))
            {
                sale.push(p);
            }
        }
    }
    let mut sale = Vec::new();
    if let Ok(d) = carpeta(&FOLDERID_Desktop) {
        buscar(&d, 0, instalacion, &mut sale);
    }
    if let Ok(d) = carpeta(&FOLDERID_Programs) {
        buscar(&d, 2, instalacion, &mut sale);
    }
    sale
}

/// Entrada de «Aplicaciones instaladas» con su botón de desinstalar.
pub fn registrar(clave: &str, carpeta: &Path, bytes: u64) -> io::Result<()> {
    let k = windows_registry::CURRENT_USER
        .create(clave)
        .map_err(io::Error::other)?;
    let exe = carpeta.join(instalar::EXE);
    let des = carpeta.join(instalar::DESINSTALADOR);
    let poner = |nombre: &str, valor: &str| k.set_string(nombre, valor).map_err(io::Error::other);
    poner("DisplayName", "Axolot")?;
    poner("DisplayVersion", env!("CARGO_PKG_VERSION"))?;
    poner("Publisher", "Axolot")?;
    poner("DisplayIcon", &format!("{},0", exe.display()))?;
    poner("InstallLocation", &carpeta.display().to_string())?;
    poner(
        "UninstallString",
        &format!("\"{}\" --desinstalar", des.display()),
    )?;
    poner(
        "QuietUninstallString",
        &format!("\"{}\" --desinstalar --silencioso", des.display()),
    )?;
    k.set_u32("NoModify", 1).map_err(io::Error::other)?;
    k.set_u32("NoRepair", 1).map_err(io::Error::other)?;
    let kb = u32::try_from(bytes / 1024).unwrap_or(u32::MAX);
    k.set_u32("EstimatedSize", kb).map_err(io::Error::other)
}

pub fn quitar_registro(clave: &str) {
    let _ = windows_registry::CURRENT_USER.remove_tree(clave);
}

/// Quita el arranque con Windows de la cámara virtual si es de esta instalación.
pub fn quitar_arranque(carpeta: &Path) {
    let Ok(k) = windows_registry::CURRENT_USER.create(CLAVE_ARRANQUE) else {
        return;
    };
    if let Ok(cmd) = k.get_string(VALOR_ARRANQUE) {
        let exe = cmd.trim_start_matches('"');
        if dentro_de(Path::new(exe.split('"').next().unwrap_or(exe)), carpeta) {
            let _ = k.remove_value(VALOR_ARRANQUE);
        }
    }
}

/// Abre Axolot recién instalado.
pub fn abrir_axolot(carpeta: &Path) -> io::Result<()> {
    Command::new(carpeta.join(instalar::EXE))
        .current_dir(carpeta)
        .spawn()
        .map(|_| ())
}

/// El desinstalador no puede borrarse a sí mismo mientras corre: un `cmd` oculto lo borra unos
/// segundos después y quita la carpeta si quedó vacía (`rmdir` sin `/s` no borra nada más).
pub fn borrar_al_salir(exe: &Path, carpeta: &Path) -> io::Result<()> {
    let comillas = |p: &Path| format!("\"{}\"", p.display());
    let orden = format!(
        "/d /c ping -n 3 127.0.0.1 >nul & del /f /q {} >nul 2>&1 & rmdir {} >nul 2>&1",
        comillas(exe),
        comillas(carpeta)
    );
    Command::new("cmd.exe")
        .raw_arg(orden)
        .current_dir(std::env::temp_dir())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
}

/// Icono de la aplicación (recurso 1 de este exe) para los diálogos.
pub fn icono_app() -> Option<windows::Win32::UI::WindowsAndMessaging::HICON> {
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::LoadIconW;
    // SAFETY: el recurso 1 es el icono que mete build.rs (MAKEINTRESOURCE(1): un id, no una
    // dirección; por eso without_provenance y no dangling, que valdría 2).
    unsafe {
        let m = GetModuleHandleW(PCWSTR::null()).ok()?;
        LoadIconW(Some(m.into()), PCWSTR(std::ptr::without_provenance(1))).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dentro_de_la_carpeta() {
        let c = Path::new(r"C:\Users\x\AppData\Local\Axolot");
        assert!(dentro_de(
            Path::new(r"c:\users\x\appdata\local\axolot\axolot.exe"),
            c
        ));
        assert!(dentro_de(
            Path::new(r"C:\Users\x\AppData\Local\Axolot\data\a"),
            c
        ));
        assert!(!dentro_de(
            Path::new(r"C:\Users\x\AppData\Local\AxolotViejo\axolot.exe"),
            c
        ));
        assert!(!dentro_de(c, c));
    }

    #[test]
    fn carpetas_de_windows() {
        iniciar_com();
        let c = carpeta_instalacion().unwrap();
        assert!(c.ends_with("Axolot"), "{}", c.display());
        assert!(acceso_inicio().unwrap().ends_with("Axolot.lnk"));
    }

    /// Crea y lee un acceso directo en una carpeta temporal.
    #[test]
    fn acceso_directo_ida_y_vuelta() {
        iniciar_com();
        let dir = std::env::temp_dir().join(format!("axolot-lnk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("axolot.exe");
        std::fs::write(&exe, b"MZ").unwrap();
        let lnk = dir.join("accesos").join("Axolot.lnk");
        crear_acceso(&lnk, &exe, "prueba").unwrap();
        let destino = destino_de_acceso(&lnk).unwrap();
        assert!(dentro_de(&destino, &dir), "{}", destino.display());
        quitar_acceso(&lnk, Path::new(r"C:\otra\carpeta"));
        assert!(lnk.exists(), "no se borra si apunta a otra instalación");
        quitar_acceso(&lnk, &dir);
        assert!(!lnk.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Solo lee el escritorio y el menú Inicio reales.
    #[test]
    fn ningun_acceso_a_una_carpeta_que_no_existe() {
        iniciar_com();
        assert!(accesos_a(Path::new(r"C:\no\existe\Axolot")).is_empty());
    }

    /// Escribe y borra una clave de prueba en HKCU (no la de Axolot).
    #[test]
    fn registro_de_prueba() {
        let clave = format!(
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\AxolotPrueba-{}",
            std::process::id()
        );
        let carpeta = Path::new(r"C:\Prueba\Axolot");
        registrar(&clave, carpeta, 5 * 1024 * 1024).unwrap();
        let k = windows_registry::CURRENT_USER.open(&clave).unwrap();
        assert_eq!(k.get_string("DisplayName").unwrap(), "Axolot");
        assert_eq!(k.get_u32("EstimatedSize").unwrap(), 5 * 1024);
        assert_eq!(
            k.get_string("UninstallString").unwrap(),
            "\"C:\\Prueba\\Axolot\\desinstalar.exe\" --desinstalar"
        );
        drop(k);
        quitar_registro(&clave);
        assert!(windows_registry::CURRENT_USER.open(&clave).is_err());
    }
}
