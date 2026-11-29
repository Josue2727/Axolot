//! Lo que toca Windows fuera de la carpeta: accesos directos, la entrada de «Aplicaciones
//! instaladas», el arranque con Windows de la cámara virtual, el borrado del desinstalador al
//! salir, pedir permiso de administrador y el `.msi` instalado.
//!
//! Para el usuario ([`Alcance::Usuario`]) todo va al perfil y a HKCU, sin administrador. Para
//! todos ([`Alcance::Todos`]) va a Archivos de programa, al menú Inicio común, al escritorio
//! público y a HKLM (hace falta administrador).

use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use windows::Win32::Storage::FileSystem::GetLongPathNameW;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, IPersistFile, STGM_READ,
};
use windows::Win32::UI::Shell::{
    FOLDERID_CommonPrograms, FOLDERID_Desktop, FOLDERID_LocalAppData, FOLDERID_ProgramFiles,
    FOLDERID_Programs, FOLDERID_PublicDesktop, IShellLinkW, KNOWN_FOLDER_FLAG,
    SHGetKnownFolderPath, ShellLink,
};
use windows::core::{GUID, HSTRING, Interface, PCWSTR};

use crate::instalar;

/// Clave de «Aplicaciones instaladas» de Axolot (en HKCU o en HKLM según el alcance).
pub const CLAVE_DESINSTALAR: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Axolot";

/// Para quién se instala.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Alcance {
    /// Solo el usuario actual, sin administrador.
    #[default]
    Usuario,
    /// Todos los usuarios del equipo (administrador).
    Todos,
}

/// Los nombres que usa el instalador. Los de prueba (`--prueba NOMBRE`) no chocan con Axolot
/// instalado: otra carpeta, otra entrada de «Aplicaciones instaladas», otros accesos y el `.msi`
/// de prueba del mismo nombre (ver `instalador_msi::Identidad::prueba`).
#[derive(Debug, Clone)]
pub struct Nombres {
    /// Nombre visible (accesos y «Aplicaciones instaladas»).
    pub nombre: String,
    /// Carpeta de instalación (dentro de `%LOCALAPPDATA%` o de Archivos de programa).
    pub carpeta: String,
    pub clave_desinstalar: String,
    /// UpgradeCode del `.msi` que se reemplaza.
    pub codigo_msi: String,
    /// `Some(nombre)` en las pruebas (va también en la orden de desinstalar).
    pub prueba: Option<String>,
}

impl Nombres {
    pub fn axolot() -> Self {
        Nombres {
            nombre: "Axolot".into(),
            carpeta: "Axolot".into(),
            clave_desinstalar: CLAVE_DESINSTALAR.into(),
            codigo_msi: crate::instalador_msi::CODIGO_ACTUALIZACION.into(),
            prueba: None,
        }
    }

    pub fn prueba(sufijo: &str) -> Self {
        let msi = crate::instalador_msi::Identidad::prueba(sufijo);
        Nombres {
            nombre: msi.nombre,
            carpeta: msi.carpeta,
            clave_desinstalar: msi.clave_exe,
            codigo_msi: msi.codigo_actualizacion,
            prueba: Some(sufijo.to_owned()),
        }
    }
}

static NOMBRES: OnceLock<Nombres> = OnceLock::new();

/// Fija los nombres (una vez, al empezar). Sin llamarla, son los de Axolot.
pub fn usar_nombres(n: Nombres) {
    let _ = NOMBRES.set(n);
}

pub fn nombres() -> &'static Nombres {
    // En las pruebas, siempre los de prueba: ninguna puede tocar Axolot instalado.
    NOMBRES.get_or_init(|| if cfg!(test) { Nombres::prueba("unidad") } else { Nombres::axolot() })
}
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

/// Donde se instala: `%LOCALAPPDATA%\Axolot` (usuario) o `C:\Program Files\Axolot` (todos).
pub fn carpeta_instalacion(alcance: Alcance) -> io::Result<PathBuf> {
    let base = match alcance {
        Alcance::Usuario => FOLDERID_LocalAppData,
        Alcance::Todos => FOLDERID_ProgramFiles,
    };
    Ok(carpeta(&base)?.join(&nombres().carpeta))
}

fn lnk() -> String {
    format!("{}.lnk", nombres().nombre)
}

/// Acceso del menú Inicio (el del usuario o el común).
pub fn acceso_inicio(alcance: Alcance) -> io::Result<PathBuf> {
    let base = match alcance {
        Alcance::Usuario => FOLDERID_Programs,
        Alcance::Todos => FOLDERID_CommonPrograms,
    };
    Ok(carpeta(&base)?.join(lnk()))
}

/// Acceso del escritorio (el del usuario o el público).
pub fn acceso_escritorio(alcance: Alcance) -> io::Result<PathBuf> {
    let base = match alcance {
        Alcance::Usuario => FOLDERID_Desktop,
        Alcance::Todos => FOLDERID_PublicDesktop,
    };
    Ok(carpeta(&base)?.join(lnk()))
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
///
/// También si una de las dos viene con nombres cortos 8.3 y la otra no (el TEMP de algunas
/// cuentas es `C:\Users\RUNNER~1\…`, y un acceso directo guarda la ruta larga).
pub fn dentro_de(ruta: &Path, carpeta: &Path) -> bool {
    fn empieza(ruta: &Path, carpeta: &Path) -> bool {
        let a = ruta.to_string_lossy().to_lowercase();
        let b = carpeta.to_string_lossy().to_lowercase();
        let b = b.trim_end_matches('\\');
        a.starts_with(b) && a[b.len()..].starts_with('\\')
    }
    empieza(ruta, carpeta) || empieza(&ruta_larga(ruta), &ruta_larga(carpeta))
}

/// `ruta` con los nombres largos de la parte que existe (lo que ya no existe, como un exe recién
/// borrado, se agrega igual al final).
fn ruta_larga(ruta: &Path) -> PathBuf {
    use std::os::windows::ffi::OsStringExt;
    let mut resto = Vec::new();
    let mut p = ruta;
    loop {
        let mut buf = [0u16; 1024];
        // SAFETY: `buf` es un búfer válido del tamaño que se pasa.
        let n = unsafe { GetLongPathNameW(&HSTRING::from(p), Some(&mut buf)) } as usize;
        if n > 0 && n < buf.len() {
            let mut larga = PathBuf::from(std::ffi::OsString::from_wide(&buf[..n]));
            larga.extend(resto.iter().rev());
            return larga;
        }
        let (Some(padre), Some(nombre)) = (p.parent(), p.file_name()) else {
            return ruta.to_path_buf();
        };
        resto.push(nombre);
        p = padre;
    }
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
    for escritorio in [FOLDERID_Desktop, FOLDERID_PublicDesktop] {
        if let Ok(d) = carpeta(&escritorio) {
            buscar(&d, 0, instalacion, &mut sale);
        }
    }
    for menu in [FOLDERID_Programs, FOLDERID_CommonPrograms] {
        if let Ok(d) = carpeta(&menu) {
            buscar(&d, 2, instalacion, &mut sale);
        }
    }
    sale
}

fn raiz(alcance: Alcance) -> &'static windows_registry::Key {
    match alcance {
        Alcance::Usuario => windows_registry::CURRENT_USER,
        Alcance::Todos => windows_registry::LOCAL_MACHINE,
    }
}

/// Una instalación hecha con este instalador (su entrada de «Aplicaciones instaladas»).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registrada {
    pub alcance: Alcance,
    pub carpeta: PathBuf,
    pub version: String,
}

/// La instalación registrada de este alcance, si hay.
pub fn registrada(alcance: Alcance) -> Option<Registrada> {
    let k = raiz(alcance).open(&nombres().clave_desinstalar).ok()?;
    let carpeta = PathBuf::from(k.get_string("InstallLocation").ok()?);
    let version = k.get_string("DisplayVersion").unwrap_or_default();
    Some(Registrada { alcance, carpeta, version })
}

/// La instalación registrada (primero la del usuario: es la que ve quien instala).
pub fn alguna_registrada() -> Option<Registrada> {
    registrada(Alcance::Usuario).or_else(|| registrada(Alcance::Todos))
}

/// Lo que va después de `desinstalar.exe` en la orden de desinstalar.
pub fn orden_desinstalar(alcance: Alcance) -> String {
    let mut o = String::from("--desinstalar");
    if alcance == Alcance::Todos {
        o.push_str(" --todos");
    }
    if let Some(p) = &nombres().prueba {
        o.push_str(&format!(" --prueba {}", comillas_arg(p)));
    }
    o
}

/// Entrada de «Aplicaciones instaladas» con su botón de desinstalar.
pub fn registrar(alcance: Alcance, carpeta: &Path, bytes: u64) -> io::Result<()> {
    let k = raiz(alcance)
        .create(&nombres().clave_desinstalar)
        .map_err(io::Error::other)?;
    let exe = carpeta.join(instalar::EXE);
    let des = carpeta.join(instalar::DESINSTALADOR);
    let poner = |nombre: &str, valor: &str| k.set_string(nombre, valor).map_err(io::Error::other);
    let orden = orden_desinstalar(alcance);
    poner("DisplayName", &nombres().nombre)?;
    poner("DisplayVersion", env!("CARGO_PKG_VERSION"))?;
    poner("Publisher", "Axolot")?;
    poner("DisplayIcon", &format!("{},0", exe.display()))?;
    poner("InstallLocation", &carpeta.display().to_string())?;
    poner("UninstallString", &format!("\"{}\" {orden}", des.display()))?;
    poner(
        "QuietUninstallString",
        &format!("\"{}\" {orden} --silencioso", des.display()),
    )?;
    k.set_u32("NoModify", 1).map_err(io::Error::other)?;
    k.set_u32("NoRepair", 1).map_err(io::Error::other)?;
    let kb = u32::try_from(bytes / 1024).unwrap_or(u32::MAX);
    k.set_u32("EstimatedSize", kb).map_err(io::Error::other)
}

pub fn quitar_registro(alcance: Alcance) {
    let _ = raiz(alcance).remove_tree(&nombres().clave_desinstalar);
}

/// «Actualizar automáticamente al abrir», elegido en el instalador. Queda en
/// `HKCU\Software\<carpeta>` hasta que Axolot lo pasa a sus ajustes al abrir (ver
/// `chiaki_plus::actualizar::tomar_eleccion_del_instalador`): así no choca con un Axolot
/// abierto, que al guardar pisaría un `settings.ini` cambiado por fuera.
const VALOR_ACTUALIZAR: &str = "ActualizarAlAbrir";

fn clave_eleccion() -> String {
    format!(r"Software\{}", nombres().carpeta)
}

/// Deja lo elegido para que Axolot lo tome al abrir.
pub fn dejar_actualizar_solo(si: bool) -> io::Result<()> {
    let k = windows_registry::CURRENT_USER
        .create(clave_eleccion())
        .map_err(io::Error::other)?;
    k.set_u32(VALOR_ACTUALIZAR, u32::from(si))
        .map_err(io::Error::other)
}

/// Lo que hay elegido ahora: lo que dejó otro instalador y Axolot todavía no tomó, o lo de los
/// ajustes de lo instalado en `destino`. Una instalación nueva: no.
pub fn actualizar_solo_actual(destino: &Path) -> bool {
    if let Ok(v) = windows_registry::CURRENT_USER
        .open(clave_eleccion())
        .and_then(|k| k.get_u32(VALOR_ACTUALIZAR))
    {
        return v != 0;
    }
    // Solo si ya está instalado ahí: antes de instalar no se crea ninguna carpeta.
    if !destino.join("axolot.exe").is_file() {
        return false;
    }
    use chiaki_settings::app_paths;
    let ajustes = app_paths::settings_file_in(&app_paths::base_para_exe(destino), "");
    chiaki_settings::Settings::peek_bool_in(
        &ajustes,
        chiaki_settings::settings::KEY_ACTUALIZAR_AL_ABRIR,
        false,
    )
}

/// Al desinstalar: lo que haya quedado sin tomar (y la clave, si queda vacía).
pub fn quitar_actualizar_solo() {
    let clave = clave_eleccion();
    let Ok(k) = windows_registry::CURRENT_USER.open(&clave) else {
        return;
    };
    if k.get_u32(VALOR_ACTUALIZAR).is_ok()
        && let Ok(k) = windows_registry::CURRENT_USER.create(&clave)
    {
        let _ = k.remove_value(VALOR_ACTUALIZAR);
    }
    let vacia = k.values().is_ok_and(|mut v| v.next().is_none())
        && k.keys().is_ok_and(|mut s| s.next().is_none());
    if vacia {
        let _ = windows_registry::CURRENT_USER.remove_tree(&clave);
    }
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

/// Un argumento para la línea de comandos de Windows (las reglas de CommandLineToArgvW).
pub fn comillas_arg(a: &str) -> String {
    if !a.is_empty() && !a.contains([' ', '\t', '"']) {
        return a.to_owned();
    }
    let mut o = String::from('"');
    let mut barras = 0;
    for c in a.chars() {
        match c {
            '\\' => barras += 1,
            '"' => {
                o.push_str(&"\\".repeat(barras * 2 + 1));
                o.push('"');
                barras = 0;
            }
            _ => {
                o.push_str(&"\\".repeat(barras));
                o.push(c);
                barras = 0;
            }
        }
    }
    o.push_str(&"\\".repeat(barras * 2));
    o.push('"');
    o
}

/// ¿Este proceso corre como administrador (elevado)?
pub fn elevado() -> bool {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    // SAFETY: el token se cierra; el búfer es un TOKEN_ELEVATION local de su tamaño.
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut e = TOKEN_ELEVATION::default();
        let mut largo = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut e as *mut TOKEN_ELEVATION as *mut _),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut largo,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && e.TokenIsElevated != 0
    }
}

/// Vuelve a abrir este programa como administrador (Windows pregunta) con `args` y espera a que
/// termine. `Ok(None)` si en la pregunta se dijo que no. Bloquea: no llamarla desde la ventana.
pub fn como_administrador(args: &[String], ventana: Option<isize>) -> io::Result<Option<u32>> {
    use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, HWND};
    use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
    use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let exe = std::env::current_exe()?;
    let linea = args.iter().map(|a| comillas_arg(a)).collect::<Vec<_>>().join(" ");
    let verbo = HSTRING::from("runas");
    let archivo = HSTRING::from(exe.as_os_str());
    let parametros = HSTRING::from(linea);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        hwnd: HWND(ventana.unwrap_or(0) as *mut _),
        lpVerb: PCWSTR(verbo.as_ptr()),
        lpFile: PCWSTR(archivo.as_ptr()),
        lpParameters: PCWSTR(parametros.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: las cadenas viven hasta el final; el proceso se espera y se cierra.
    unsafe {
        if let Err(e) = ShellExecuteExW(&mut info) {
            if e.code() == ERROR_CANCELLED.to_hresult() {
                return Ok(None);
            }
            return Err(io::Error::other(e));
        }
        let proceso = info.hProcess;
        WaitForSingleObject(proceso, INFINITE);
        let mut codigo = 0u32;
        let r = GetExitCodeProcess(proceso, &mut codigo);
        let _ = CloseHandle(proceso);
        r.map_err(io::Error::other)?;
        Ok(Some(codigo))
    }
}

/// Axolot instalado con el `.msi`.
#[derive(Debug, Clone)]
pub struct ConMsi {
    pub codigo: String,
    pub alcance: Alcance,
    pub carpeta: Option<PathBuf>,
    pub version: String,
}

/// ¿Está instalado con el `.msi`? (el de los nombres actuales).
pub fn msi_instalado() -> Option<ConMsi> {
    use windows::Win32::System::ApplicationInstallationAndServicing::{
        INSTALLPROPERTY_INSTALLLOCATION, INSTALLPROPERTY_VERSIONSTRING, MSIINSTALLCONTEXT,
        MSIINSTALLCONTEXT_MACHINE, MSIINSTALLCONTEXT_USERUNMANAGED, MsiEnumRelatedProductsW,
        MsiGetProductInfoExW,
    };
    use windows::core::PWSTR;
    let uc = HSTRING::from(nombres().codigo_msi.as_str());
    let mut buf = [0u16; 39];
    // SAFETY: búferes locales con su largo.
    unsafe {
        if MsiEnumRelatedProductsW(&uc, None, 0, PWSTR(buf.as_mut_ptr())) != 0 {
            return None;
        }
        let codigo = String::from_utf16_lossy(&buf[..38]);
        let producto = HSTRING::from(codigo.as_str());
        let dato = |contexto: MSIINSTALLCONTEXT, propiedad: PCWSTR| -> Option<String> {
            let mut v = vec![0u16; 1024];
            let mut largo = v.len() as u32;
            let r = MsiGetProductInfoExW(&producto, PCWSTR::null(), contexto, propiedad, Some(PWSTR(v.as_mut_ptr())), Some(&mut largo));
            (r == 0).then(|| String::from_utf16_lossy(&v[..largo as usize]))
        };
        for (contexto, alcance) in [(MSIINSTALLCONTEXT_USERUNMANAGED, Alcance::Usuario), (MSIINSTALLCONTEXT_MACHINE, Alcance::Todos)] {
            if let Some(version) = dato(contexto, INSTALLPROPERTY_VERSIONSTRING) {
                let carpeta = dato(contexto, INSTALLPROPERTY_INSTALLLOCATION).filter(|c| !c.is_empty()).map(PathBuf::from);
                return Some(ConMsi { codigo, alcance, carpeta, version });
            }
        }
        None
    }
}

/// Desinstala la versión del `.msi` (sin ventanas; los datos del usuario se quedan).
pub fn quitar_msi(codigo: &str) -> io::Result<()> {
    let r = Command::new("msiexec.exe")
        .args(["/x", codigo, "/qn", "/norestart"])
        .creation_flags(CREATE_NO_WINDOW)
        .status()?;
    // 3010: hace falta reiniciar (no debería con Axolot, pero no es un error).
    match r.code() {
        Some(0 | 3010) => Ok(()),
        c => Err(io::Error::other(format!("msiexec /x {codigo} exited with {c:?}"))),
    }
}

/// ¿Hay un lector de pantalla? (entonces se usan los diálogos de Windows, que lee bien).
pub fn lector_de_pantalla() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{SPI_GETSCREENREADER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW};
    let mut hay = windows::core::BOOL(0);
    // SAFETY: SPI_GETSCREENREADER escribe un BOOL.
    unsafe {
        SystemParametersInfoW(SPI_GETSCREENREADER, 0, Some(&mut hay as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).is_ok()
            && hay.as_bool()
    }
}

/// El alto del área de trabajo de la pantalla principal (sin la barra de tareas), en píxeles
/// lógicos (como gpui).
pub fn alto_de_trabajo() -> Option<f32> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::HiDpi::GetDpiForSystem;
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };
    let mut r = RECT::default();
    // SAFETY: el RECT es local y del tamaño que pide SPI_GETWORKAREA.
    unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut r as *mut RECT as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .ok()?;
        let escala = GetDpiForSystem().max(96) as f32 / 96.0;
        Some((r.bottom - r.top) as f32 / escala)
    }
}

/// La ventana de este hilo con el título `titulo` (la de gpui, para el marco y el icono).
pub fn ventana_del_hilo(titulo: &str) -> Option<isize> {
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::{EnumThreadWindows, GetWindowTextW};
    struct Busca<'a> {
        titulo: &'a str,
        hallada: Option<isize>,
    }
    unsafe extern "system" fn cada(hwnd: HWND, l: LPARAM) -> windows::core::BOOL {
        // SAFETY: `l` es el `Busca` de abajo, vivo mientras dura EnumThreadWindows.
        let b = unsafe { &mut *(l.0 as *mut Busca) };
        let mut t = [0u16; 256];
        // SAFETY: búfer local con su largo.
        let n = unsafe { GetWindowTextW(hwnd, &mut t) };
        if n > 0 && String::from_utf16_lossy(&t[..n as usize]) == b.titulo {
            b.hallada = Some(hwnd.0 as isize);
            return false.into();
        }
        true.into()
    }
    let mut b = Busca { titulo, hallada: None };
    // SAFETY: `b` vive hasta que vuelve.
    unsafe {
        let _ = EnumThreadWindows(GetCurrentThreadId(), Some(cada), LPARAM(&mut b as *mut Busca as isize));
    }
    b.hallada
}

/// El marco de la ventana como la app: oscuro, la barra de título del color de fondo, y el
/// icono de Axolot (en la barra de tareas y en Alt+Tab).
pub fn retocar_marco(hwnd: isize, fondo: u32, texto: u32) {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::Graphics::Dwm::{
        DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute,
    };
    use windows::Win32::UI::WindowsAndMessaging::{ICON_BIG, ICON_SMALL, SendMessageW, WM_SETICON};
    let hwnd = HWND(hwnd as *mut _);
    // 0xRRGGBB → COLORREF (0x00BBGGRR).
    let colorref = |c: u32| ((c & 0xFF) << 16) | (c & 0xFF00) | ((c >> 16) & 0xFF);
    let oscuro = windows::core::BOOL(1);
    let (f, t) = (colorref(fondo), colorref(texto));
    // SAFETY: atributos de la propia ventana con valores locales de su tamaño. En Windows 10 los
    // colores no existen y fallan sin más.
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &oscuro as *const _ as *const _, 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, &f as *const u32 as *const _, 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_TEXT_COLOR, &t as *const u32 as *const _, 4);
        if let Some(icono) = icono_app() {
            for cual in [ICON_SMALL, ICON_BIG] {
                SendMessageW(hwnd, WM_SETICON, Some(WPARAM(cual as usize)), Some(LPARAM(icono.0 as isize)));
            }
        }
    }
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

    /// Con nombres cortos 8.3 de un lado y largos del otro (el CI de GitHub tiene el TEMP así).
    #[test]
    fn dentro_de_con_nombres_cortos() {
        use std::os::windows::ffi::OsStringExt;
        use windows::Win32::Storage::FileSystem::GetShortPathNameW;
        let largo =
            std::env::temp_dir().join(format!("axolot nombre largo {}", std::process::id()));
        std::fs::create_dir_all(largo.join("sub")).unwrap();
        let mut buf = [0u16; 1024];
        // SAFETY: `buf` es un búfer válido del tamaño que se pasa.
        let n = unsafe { GetShortPathNameW(&HSTRING::from(largo.as_path()), Some(&mut buf)) }
            as usize;
        let corto = PathBuf::from(std::ffi::OsString::from_wide(&buf[..n.min(buf.len())]));
        let hay_8_3 = n > 0 && corto != largo;
        if hay_8_3 {
            assert!(dentro_de(&largo.join("sub").join("axolot.exe"), &corto));
            assert!(dentro_de(&corto.join("sub"), &largo));
            // Lo que ya no existe también: el exe recién borrado.
            assert!(dentro_de(&corto.join("no-existe").join("axolot.exe"), &largo));
            assert!(!dentro_de(&corto, &largo));
        }
        let _ = std::fs::remove_dir_all(&largo);
        eprintln!("8.3 en este disco: {hay_8_3} ({})", corto.display());
    }

    #[test]
    fn carpetas_de_windows() {
        iniciar_com();
        // En las pruebas los nombres son los de prueba (ver `nombres`).
        let c = carpeta_instalacion(Alcance::Usuario).unwrap();
        assert!(c.ends_with("AxolotPrueba-unidad"), "{}", c.display());
        let t = carpeta_instalacion(Alcance::Todos).unwrap();
        assert!(t.ends_with("AxolotPrueba-unidad") && t != c, "{}", t.display());
        assert!(acceso_inicio(Alcance::Usuario).unwrap().ends_with("Axolot Prueba unidad.lnk"));
        assert_ne!(acceso_inicio(Alcance::Usuario).unwrap(), acceso_inicio(Alcance::Todos).unwrap());
        assert_ne!(acceso_escritorio(Alcance::Usuario).unwrap(), acceso_escritorio(Alcance::Todos).unwrap());
    }

    #[test]
    fn argumentos_con_comillas() {
        assert_eq!(comillas_arg("--todos"), "--todos");
        assert_eq!(comillas_arg(""), "\"\"");
        assert_eq!(comillas_arg(r"C:\Program Files\Axolot"), r#""C:\Program Files\Axolot""#);
        // La barra del final se dobla para que no escape la comilla de cierre.
        assert_eq!(comillas_arg(r"C:\Mi carpeta\"), r#""C:\Mi carpeta\\""#);
        assert_eq!(comillas_arg(r#"a"b"#), r#""a\"b""#);
        assert_eq!(comillas_arg(r#"a\"b c"#), r#""a\\\"b c""#);
    }

    #[test]
    fn nombres_de_prueba() {
        let p = Nombres::prueba("x");
        let a = Nombres::axolot();
        assert_ne!(p.carpeta, a.carpeta);
        assert_ne!(p.clave_desinstalar, a.clave_desinstalar);
        assert_ne!(p.codigo_msi, a.codigo_msi);
        assert_eq!(p.prueba.as_deref(), Some("x"));
        assert!(p.clave_desinstalar.starts_with(CLAVE_DESINSTALAR));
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

    /// Escribe y borra la entrada de prueba en HKCU (no la de Axolot).
    #[test]
    fn registro_de_prueba() {
        let clave = nombres().clave_desinstalar.clone();
        assert!(clave.ends_with("AxolotPrueba-unidad"), "{clave}");
        let carpeta = Path::new(r"C:\Prueba\Axolot");
        registrar(Alcance::Usuario, carpeta, 5 * 1024 * 1024).unwrap();
        let k = windows_registry::CURRENT_USER.open(&clave).unwrap();
        assert_eq!(k.get_string("DisplayName").unwrap(), "Axolot Prueba unidad");
        assert_eq!(k.get_u32("EstimatedSize").unwrap(), 5 * 1024);
        assert_eq!(
            k.get_string("UninstallString").unwrap(),
            "\"C:\\Prueba\\Axolot\\desinstalar.exe\" --desinstalar --prueba unidad"
        );
        drop(k);
        let r = registrada(Alcance::Usuario).unwrap();
        assert_eq!(r.carpeta, carpeta);
        assert_eq!(r.version, env!("CARGO_PKG_VERSION"));
        quitar_registro(Alcance::Usuario);
        assert!(windows_registry::CURRENT_USER.open(&clave).is_err());
        assert!(registrada(Alcance::Usuario).is_none());
        assert_eq!(orden_desinstalar(Alcance::Todos), "--desinstalar --todos --prueba unidad");
    }
}
