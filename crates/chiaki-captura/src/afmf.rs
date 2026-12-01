// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Extra: AMD Fluid Motion Frames (AFMF) del driver, desde el menú del visor.
//!
//! Va por ADLX (`amdadlx64.dll`, viene con el driver Adrenalin), la biblioteca oficial de AMD
//! para los ajustes del driver. AFMF es un ajuste global: vale para toda la tarjeta y todos los
//! juegos (lo dice `IsAMDFluidMotionFramesChanged` en `I3DSettings1.h`). Por eso el visor lo
//! enciende solo mientras está abierto y, al cerrarse, lo apaga si lo encendió él. Si ya estaba
//! encendido en Adrenalin, no lo toca.
//!
//! Si el visor se cierra de golpe (se cuelga, lo matan, se apaga el PC), queda la nota
//! `afmf-visor.txt` con su PID en la carpeta de datos, y AFMF se apaga al abrir otra vez Axolot
//! o el visor ([`devolver_si_quedo`]).
//!
//! Del SDK (ADLX 2.0, `SDK/Include` de GPUOpen-LibrariesAndSDKs/ADLX) solo hace falta lo mínimo:
//! las tablas de funciones de C de `IADLXSystem`, `IADLX3DSettingsServices1` e
//! `IADLX3DAMDFluidMotionFrames`.
//!
//! Extra: también lee (sin cambiar nada) si cada pantalla tiene **AMD FreeSync** encendido
//! ([`freesync`]: `IADLXDisplayServices`, `IADLXDisplayList`, `IADLXDisplay` e
//! `IADLXDisplayFreeSync`, de `IDisplays.h` e `IDisplaySettings.h`). La fluidez lo usa para
//! presentar cada cuadro a su hora exacta en vez de esperar al refresco fijo del monitor.

use std::ffi::c_void;
use std::fmt;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::sync::{Mutex, OnceLock};

use windows::core::{s, w, PCWSTR, PWSTR};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};

/// `ADLX_RESULT` (enum de C, `ADLXDefines.h`).
type Resultado = i32;
const ADLX_OK: Resultado = 0;
const ADLX_ALREADY_ENABLED: Resultado = 1;
const ADLX_ALREADY_INITIALIZED: Resultado = 2;
const ADLX_NOT_SUPPORTED: Resultado = 12;

/// Versión de las cabeceras que se siguieron: `ADLX_MAKE_FULL_VER(2, 0, 0, 125)`.
const ADLX_FULL_VERSION: u64 = (2u64 << 48) | 125;

/// `STILL_ACTIVE`: código de salida de un proceso que sigue corriendo.
const SIGUE_ABIERTO: u32 = 259;

/// ADLX se inicia y se termina para todo el proceso: de a una llamada por vez.
static EN_USO: Mutex<()> = Mutex::new(());

/// Nombre de la nota que deja el visor mientras AFMF está encendido por él.
const NOTA: &str = "afmf-visor.txt";

/// Firmas de `ADLX.h` (`ADLX_CDECL_CALL`).
type QueryFullVersionFn = unsafe extern "C" fn(*mut u64) -> Resultado;
type InitializeFn = unsafe extern "C" fn(u64, *mut *mut Sistema) -> Resultado;

#[repr(C)]
struct Sistema {
    vt: *const SistemaVt,
}

/// `IADLXSystemVtbl` hasta `Get3DSettingsServices`. No deriva de `IADLXInterface`: no tiene
/// Acquire/Release (es de ADLX y vive mientras ADLX esté iniciado).
#[repr(C)]
struct SistemaVt {
    /// GetHybridGraphicsType, GetGPUs y QueryInterface.
    _antes: [usize; 3],
    get_displays_services:
        unsafe extern "system" fn(*mut Sistema, *mut *mut Interfaz) -> Resultado,
    /// GetDesktopsServices, GetGPUsChangedHandling y EnableLog.
    _entre: [usize; 3],
    get_3d_settings_services:
        unsafe extern "system" fn(*mut Sistema, *mut *mut Interfaz) -> Resultado,
}

#[repr(C)]
struct Interfaz {
    vt: *const InterfazVt,
}

/// `IADLXInterface`: el principio de la tabla de las interfaces con cuenta de referencias.
#[repr(C)]
struct InterfazVt {
    _acquire: unsafe extern "system" fn(*mut Interfaz) -> i32,
    release: unsafe extern "system" fn(*mut Interfaz) -> i32,
    query_interface:
        unsafe extern "system" fn(*mut Interfaz, PCWSTR, *mut *mut c_void) -> Resultado,
}

/// `IADLX3DSettingsServices1Vtbl`.
#[repr(C)]
struct Servicios1Vt {
    _base: InterfazVt,
    /// GetAntiLag … Get3DSettingsChangedHandling: las 14 de `IADLX3DSettingsServices`.
    _antes: [usize; 14],
    get_amd_fluid_motion_frames:
        unsafe extern "system" fn(*mut Interfaz, *mut *mut Interfaz) -> Resultado,
}

/// `IADLX3DAMDFluidMotionFramesVtbl`.
#[repr(C)]
struct AfmfVt {
    _base: InterfazVt,
    is_supported: unsafe extern "system" fn(*mut Interfaz, *mut u8) -> Resultado,
    is_enabled: unsafe extern "system" fn(*mut Interfaz, *mut u8) -> Resultado,
    set_enabled: unsafe extern "system" fn(*mut Interfaz, u8) -> Resultado,
}

/// `IADLXDisplayServicesVtbl` hasta `GetFreeSync`.
#[repr(C)]
struct PantallasVt {
    _base: InterfazVt,
    _get_number_of_displays: usize,
    get_displays: unsafe extern "system" fn(*mut Interfaz, *mut *mut Interfaz) -> Resultado,
    /// Get3DLUT, GetGamut, GetGamma y GetDisplayChangedHandling.
    _antes: [usize; 4],
    get_freesync:
        unsafe extern "system" fn(*mut Interfaz, *mut Interfaz, *mut *mut Interfaz) -> Resultado,
}

/// `IADLXDisplayListVtbl` (de `IADLXList`) hasta `At_DisplayList`.
#[repr(C)]
struct ListaVt {
    _base: InterfazVt,
    size: unsafe extern "system" fn(*mut Interfaz) -> u32,
    /// Empty, Begin, End, At, Clear, Remove_Back y Add_Back.
    _antes: [usize; 7],
    at_display_list:
        unsafe extern "system" fn(*mut Interfaz, u32, *mut *mut Interfaz) -> Resultado,
}

/// `IADLXDisplayVtbl` hasta `RefreshRate`.
#[repr(C)]
struct PantallaVt {
    _base: InterfazVt,
    /// ManufacturerID, DisplayType y ConnectorType.
    _antes: [usize; 3],
    name: unsafe extern "system" fn(*mut Interfaz, *mut *const std::ffi::c_char) -> Resultado,
    _edid: usize,
    native_resolution: unsafe extern "system" fn(*mut Interfaz, *mut i32, *mut i32) -> Resultado,
    refresh_rate: unsafe extern "system" fn(*mut Interfaz, *mut f64) -> Resultado,
}

/// Extra: AMD FreeSync de una pantalla (lo que dice el driver).
#[derive(Clone, Debug, PartialEq)]
pub struct FreeSync {
    /// Nombre de la pantalla (del EDID).
    pub nombre: String,
    /// Resolución nativa.
    pub nativa: (i32, i32),
    /// Hz del modo actual.
    pub hz: f64,
    /// La pantalla y la tarjeta lo tienen.
    pub soportado: bool,
    /// Está encendido en Adrenalin.
    pub encendido: bool,
}

/// Extra: AMD FreeSync de cada pantalla conectada a la tarjeta AMD. Solo lee.
pub fn freesync() -> Result<Vec<FreeSync>, Fallo> {
    let _turno = EN_USO.lock().unwrap_or_else(|e| e.into_inner());
    let SistemaPtr(sistema) = sistema()?;
    let mut p = null_mut();
    // SAFETY: tabla de IADLXSystem (vivo: ADLX no se termina); puntero de salida válido.
    let r = unsafe { ((*(*sistema).vt).get_displays_services)(sistema, &mut p) };
    let servicios = Ptr::de("GetDisplaysServices", r, p)?;
    // SAFETY: es un IADLXDisplayServices.
    let vt = unsafe { servicios.tabla::<PantallasVt>() };
    let mut p = null_mut();
    // SAFETY: interfaz viva; puntero de salida válido.
    let r = unsafe { (vt.get_displays)(servicios.0, &mut p) };
    let lista = Ptr::de("GetDisplays", r, p)?;
    // SAFETY: es un IADLXDisplayList.
    let lvt = unsafe { lista.tabla::<ListaVt>() };
    // SAFETY: interfaz viva.
    let n = unsafe { (lvt.size)(lista.0) };
    let mut out = Vec::new();
    for i in 0..n {
        let mut p = null_mut();
        // SAFETY: índice dentro de la lista; puntero de salida válido.
        let r = unsafe { (lvt.at_display_list)(lista.0, i, &mut p) };
        let pantalla = Ptr::de("At_DisplayList", r, p)?;
        // SAFETY: es un IADLXDisplay.
        let pvt = unsafe { pantalla.tabla::<PantallaVt>() };
        let mut nombre: *const std::ffi::c_char = std::ptr::null();
        // SAFETY: interfaz viva; la cadena es de ADLX y vive lo que la pantalla.
        let leido = unsafe { (pvt.name)(pantalla.0, &mut nombre) };
        let nombre = if leido == ADLX_OK && !nombre.is_null() {
            // SAFETY: cadena de C terminada en 0 (ADLX).
            unsafe { std::ffi::CStr::from_ptr(nombre) }
                .to_string_lossy()
                .into_owned()
        } else {
            String::new()
        };
        let (mut w, mut h, mut hz) = (0i32, 0i32, 0f64);
        // SAFETY: interfaz viva; punteros de salida válidos. Si falla quedan en cero.
        unsafe {
            let _ = (pvt.native_resolution)(pantalla.0, &mut w, &mut h);
            let _ = (pvt.refresh_rate)(pantalla.0, &mut hz);
        }
        let mut p = null_mut();
        // SAFETY: servicios y pantalla vivos; puntero de salida válido.
        let r = unsafe { (vt.get_freesync)(servicios.0, pantalla.0, &mut p) };
        let (soportado, encendido) = match Ptr::de("GetFreeSync", r, p) {
            Ok(fs) => {
                // SAFETY: IADLXDisplayFreeSync tiene la misma forma que la de AFMF.
                let fvt = unsafe { fs.tabla::<AfmfVt>() };
                let (mut s, mut e) = (0u8, 0u8);
                // SAFETY: interfaz viva; punteros de salida válidos.
                comprobar("FreeSync IsSupported", unsafe {
                    (fvt.is_supported)(fs.0, &mut s)
                })?;
                if s != 0 {
                    // SAFETY: igual que arriba.
                    comprobar("FreeSync IsEnabled", unsafe { (fvt.is_enabled)(fs.0, &mut e) })?;
                }
                (s != 0, e != 0)
            }
            Err(Fallo::NoDisponible(_)) => (false, false),
            Err(e) => return Err(e),
        };
        out.push(FreeSync {
            nombre,
            nativa: (w, h),
            hz,
            soportado,
            encendido,
        });
    }
    Ok(out)
}

/// Por qué no se pudo leer o cambiar AFMF.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fallo {
    /// No hay driver AMD (falta `amdadlx64.dll`) o esta tarjeta o driver no tiene AFMF.
    NoDisponible(String),
    /// ADLX respondió con un error.
    Error(String),
}

impl fmt::Display for Fallo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Fallo::NoDisponible(e) => write!(f, "AFMF not available: {e}"),
            Fallo::Error(e) => write!(f, "AFMF: {e}"),
        }
    }
}

fn comprobar(que: &str, r: Resultado) -> Result<(), Fallo> {
    match r {
        ADLX_OK | ADLX_ALREADY_ENABLED | ADLX_ALREADY_INITIALIZED => Ok(()),
        ADLX_NOT_SUPPORTED => Err(Fallo::NoDisponible(format!("{que}: not supported"))),
        r => Err(Fallo::Error(format!("{que}: ADLX error {r}"))),
    }
}

/// Interfaz de ADLX con cuenta de referencias: se suelta al salir de alcance.
struct Ptr(*mut Interfaz);

impl Ptr {
    /// Lo que devolvió una llamada `Get…`/`QueryInterface`. Si trajo un puntero, se suelta
    /// aunque la llamada diga que falló.
    fn de(que: &str, r: Resultado, p: *mut Interfaz) -> Result<Ptr, Fallo> {
        let ptr = (!p.is_null()).then_some(Ptr(p));
        comprobar(que, r)?;
        ptr.ok_or_else(|| Fallo::Error(format!("{que}: null")))
    }

    /// La tabla de funciones vista como `T`.
    ///
    /// # Safety
    /// La tabla de esta interfaz tiene que empezar como `T`.
    unsafe fn tabla<T>(&self) -> &T {
        // SAFETY: interfaz viva; quien llama garantiza la forma de la tabla.
        unsafe { &*(*self.0).vt.cast::<T>() }
    }
}

impl Drop for Ptr {
    fn drop(&mut self) {
        // SAFETY: interfaz viva que dio ADLX; se suelta una sola vez.
        unsafe { ((*(*self.0).vt).release)(self.0) };
    }
}

/// `IADLXSystem` de este proceso.
#[derive(Clone, Copy)]
struct SistemaPtr(*mut Sistema);

// SAFETY: ADLX se usa de a un hilo por vez (ver `EN_USO`).
unsafe impl Send for SistemaPtr {}
// SAFETY: igual que arriba.
unsafe impl Sync for SistemaPtr {}

/// Carga `amdadlx64.dll` e inicia ADLX la primera vez, y lo deja así hasta que termine el
/// proceso. Probado con el driver 26.11: iniciar ADLX otra vez después de `ADLXTerminate` (con
/// la DLL cargada) tumba el proceso, y descargarla deja sus hilos sin código. Así lo usan
/// también las apps de AMD: se inicia una vez y vive lo que vive el programa.
fn sistema() -> Result<SistemaPtr, Fallo> {
    static INICIADO: OnceLock<Result<SistemaPtr, Fallo>> = OnceLock::new();
    INICIADO.get_or_init(iniciar).clone()
}

fn iniciar() -> Result<SistemaPtr, Fallo> {
    // SAFETY: es la DLL del driver de AMD en System32; sus dependencias se buscan solo ahí. No
    // se libera nunca (ver `sistema`).
    let dll = unsafe { LoadLibraryExW(w!("amdadlx64.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
        .map_err(|e| Fallo::NoDisponible(format!("amdadlx64.dll: {}", e.message())))?;
    // SAFETY: nombres y firmas de `ADLX.h` (ADLXQueryFullVersion_Fn, ADLXInitialize_Fn).
    // FARPROC y estas funciones son punteros del mismo tamaño.
    let (version_fn, iniciar) = unsafe {
        match (
            GetProcAddress(dll, s!("ADLXQueryFullVersion")),
            GetProcAddress(dll, s!("ADLXInitialize")),
        ) {
            (Some(v), Some(i)) => (
                std::mem::transmute::<unsafe extern "system" fn() -> isize, QueryFullVersionFn>(
                    v,
                ),
                std::mem::transmute::<unsafe extern "system" fn() -> isize, InitializeFn>(i),
            ),
            _ => {
                return Err(Fallo::NoDisponible(
                    "amdadlx64.dll without the ADLX functions".into(),
                ))
            }
        }
    };
    let mut version = 0u64;
    // SAFETY: puntero de salida válido.
    comprobar("ADLXQueryFullVersion", unsafe { version_fn(&mut version) })?;
    let mut sistema = null_mut();
    // Las cabeceras de 2.0, o la versión del driver si es más vieja (lo que hace falta aquí se
    // pide por nombre con QueryInterface, y si no está, falla con un error).
    // SAFETY: puntero de salida válido.
    let r = unsafe { iniciar(version.min(ADLX_FULL_VERSION), &mut sistema) };
    comprobar("ADLXInitialize", r)?;
    if sistema.is_null() {
        return Err(Fallo::Error("ADLXInitialize: null".into()));
    }
    Ok(SistemaPtr(sistema))
}

/// Corre `f` con la interfaz de AFMF y suelta todo al terminar.
fn con_afmf<T>(f: impl FnOnce(*mut Interfaz, &AfmfVt) -> Result<T, Fallo>) -> Result<T, Fallo> {
    let _turno = EN_USO.lock().unwrap_or_else(|e| e.into_inner());
    let SistemaPtr(sistema) = sistema()?;
    let mut p = null_mut();
    // SAFETY: tabla de IADLXSystem (vivo: ADLX no se termina); puntero de salida válido.
    let r = unsafe { ((*(*sistema).vt).get_3d_settings_services)(sistema, &mut p) };
    let servicios = Ptr::de("Get3DSettingsServices", r, p)?;
    let mut p: *mut c_void = null_mut();
    // SAFETY: toda interfaz empieza con la tabla de IADLXInterface; puntero de salida válido.
    let r = unsafe {
        ((*(*servicios.0).vt).query_interface)(
            servicios.0,
            w!("IADLX3DSettingsServices1"),
            &mut p,
        )
    };
    let servicios1 = Ptr::de("IADLX3DSettingsServices1", r, p.cast())?;
    let mut p = null_mut();
    // SAFETY: es un IADLX3DSettingsServices1 (pedido por nombre); puntero de salida válido.
    let r = unsafe {
        (servicios1.tabla::<Servicios1Vt>().get_amd_fluid_motion_frames)(servicios1.0, &mut p)
    };
    let afmf = Ptr::de("GetAMDFluidMotionFrames", r, p)?;
    // SAFETY: es un IADLX3DAMDFluidMotionFrames.
    let vt = unsafe { afmf.tabla::<AfmfVt>() };
    f(afmf.0, vt)
}

/// Cómo está AFMF en el driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Estado {
    /// La tarjeta y el driver lo tienen.
    pub soportado: bool,
    pub encendido: bool,
}

/// Cómo está AFMF ahora (solo lee).
pub fn estado() -> Result<Estado, Fallo> {
    con_afmf(|a, vt| {
        let mut soportado = 0u8;
        // SAFETY: interfaz viva; puntero de salida válido.
        comprobar("IsSupported", unsafe { (vt.is_supported)(a, &mut soportado) })?;
        let mut encendido = 0u8;
        if soportado != 0 {
            // SAFETY: igual que arriba.
            comprobar("IsEnabled", unsafe { (vt.is_enabled)(a, &mut encendido) })?;
        }
        Ok(Estado {
            soportado: soportado != 0,
            encendido: encendido != 0,
        })
    })
}

/// Enciende o apaga AFMF en el driver (para toda la tarjeta).
fn poner(encender: bool) -> Result<(), Fallo> {
    // SAFETY: interfaz viva.
    con_afmf(|a, vt| comprobar("SetEnabled", unsafe { (vt.set_enabled)(a, u8::from(encender)) }))
}

/// ¿Está el driver de AMD con ADLX? Solo mira si existe la DLL (no la carga).
pub fn hay_driver() -> bool {
    std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join("System32")
        .join("amdadlx64.dll")
        .is_file()
}

fn nota() -> PathBuf {
    chiaki_plus::carpeta_datos().join(NOTA)
}

/// AFMF encendido por el visor: al soltarlo se apaga otra vez y se borra la nota.
#[derive(Debug)]
pub struct Encendido(());

impl Encendido {
    /// Enciende AFMF si hace falta. `Ok(None)`: ya estaba encendido (en Adrenalin), así que el
    /// visor no lo toca ni lo apaga al cerrarse.
    pub fn encender() -> Result<Option<Encendido>, Fallo> {
        let e = estado()?;
        if !e.soportado {
            return Err(Fallo::NoDisponible("not supported by this GPU or driver".into()));
        }
        if e.encendido {
            return Ok(None);
        }
        // La nota va antes del cambio: si el proceso muere justo después, igual se devuelve.
        let ruta = nota();
        std::fs::write(&ruta, std::process::id().to_string())
            .map_err(|e| Fallo::Error(format!("{}: {e}", ruta.display())))?;
        if let Err(e) = poner(true) {
            let _ = std::fs::remove_file(&ruta);
            return Err(e);
        }
        tracing::info!("capture: AFMF turned on while the viewer is open");
        Ok(Some(Encendido(())))
    }
}

impl Drop for Encendido {
    fn drop(&mut self) {
        match poner(false) {
            Ok(()) => {
                let _ = std::fs::remove_file(nota());
                tracing::info!("capture: AFMF turned back off");
            }
            // La nota queda: se vuelve a intentar al abrir Axolot o el visor.
            Err(e) => tracing::warn!("capture: could not turn AFMF back off: {e}"),
        }
    }
}

/// Si un visor encendió AFMF y se cerró sin apagarlo, lo apaga. No hace nada si no hay nota (lo
/// normal, y entonces ni carga ADLX) o si ese visor sigue abierto.
pub fn devolver_si_quedo() {
    let ruta = nota();
    let Ok(texto) = std::fs::read_to_string(&ruta) else {
        return;
    };
    if !hay_que_devolver(&texto) {
        return;
    }
    match poner(false) {
        Ok(()) => {
            let _ = std::fs::remove_file(&ruta);
            tracing::info!("capture: AFMF turned back off (a viewer closed without doing it)");
        }
        // Sin driver AMD (cambió la tarjeta): no queda nada que devolver.
        Err(Fallo::NoDisponible(e)) => {
            let _ = std::fs::remove_file(&ruta);
            tracing::info!("capture: AFMF note dropped: {e}");
        }
        Err(e) => tracing::warn!("capture: could not turn AFMF back off: {e}"),
    }
}

/// ¿El visor que dejó la nota ya no está? Un PID ilegible cuenta como que no está.
fn hay_que_devolver(texto: &str) -> bool {
    match texto.trim().parse::<u32>() {
        Ok(pid) if pid != 0 => !es_axolot_abierto(pid),
        _ => true,
    }
}

/// ¿Sigue abierto ese proceso y es esta misma aplicación (no otro que heredó el número)?
fn es_axolot_abierto(pid: u32) -> bool {
    // SAFETY: solo consulta; el handle se cierra al final.
    let Ok(h) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return false;
    };
    let mut codigo = 0u32;
    let mut buf = [0u16; 1024];
    let mut largo = buf.len() as u32;
    // SAFETY: handle válido; punteros de salida válidos del tamaño indicado.
    let (abierto, ruta) = unsafe {
        let abierto = GetExitCodeProcess(h, &mut codigo).is_ok() && codigo == SIGUE_ABIERTO;
        let ruta = QueryFullProcessImageNameW(
            h,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut largo,
        )
        .ok()
        .map(|()| String::from_utf16_lossy(&buf[..largo as usize]));
        let _ = CloseHandle(h);
        (abierto, ruta)
    };
    let nombre = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase());
    let propio = std::env::current_exe().ok().and_then(|p| nombre(&p));
    abierto
        && match (ruta.as_deref().map(Path::new).and_then(nombre), propio) {
            (Some(a), Some(b)) => a == b,
            // Sin nombre legible: es un proceso protegido o de otro usuario, no el visor.
            _ => false,
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_nota_dice_si_el_visor_sigue_abierto() {
        // Este mismo proceso está abierto y es «esta aplicación»: no se toca.
        assert!(es_axolot_abierto(std::process::id()));
        assert!(!hay_que_devolver(&std::process::id().to_string()));
        assert!(!hay_que_devolver(&format!(" {}\r\n", std::process::id())));
        // Nota rota o vacía: se devuelve.
        assert!(hay_que_devolver(""));
        assert!(hay_que_devolver("abc"));
        assert!(hay_que_devolver("0"));
        // El proceso del sistema (PID 4) no es Axolot.
        assert!(!es_axolot_abierto(4));
        // Otro programa abierto (un cmd que espera una tecla) tampoco.
        use std::os::windows::process::CommandExt;
        let mut otro = std::process::Command::new("cmd")
            .args(["/c", "pause"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .spawn()
            .expect("cmd");
        let pid = otro.id();
        let abierto = es_axolot_abierto(pid);
        let _ = otro.kill();
        let _ = otro.wait();
        assert!(!abierto);
        assert!(hay_que_devolver(&pid.to_string()));
    }

    #[test]
    fn resultados_de_adlx() {
        assert_eq!(comprobar("x", ADLX_OK), Ok(()));
        assert_eq!(comprobar("x", ADLX_ALREADY_ENABLED), Ok(()));
        assert!(matches!(comprobar("x", ADLX_NOT_SUPPORTED), Err(Fallo::NoDisponible(_))));
        assert!(matches!(comprobar("x", 3), Err(Fallo::Error(_))));
        assert_eq!(ADLX_FULL_VERSION, 0x0002_0000_0000_007D);
    }

    /// Solo lee: en un PC sin AMD (como el CI) tiene que decir «no disponible», nunca caerse.
    #[test]
    fn leer_afmf_no_cambia_nada() {
        let inicio = std::time::Instant::now();
        match estado() {
            Ok(e) => eprintln!("AFMF: {e:?} ({:?})", inicio.elapsed()),
            Err(Fallo::NoDisponible(e)) => {
                eprintln!("AFMF not available: {e}");
                if !hay_driver() {
                    assert!(e.contains("amdadlx64.dll"), "{e}");
                }
            }
            Err(e) => panic!("{e}"),
        }
        // Otra vez en el mismo proceso (ADLX ya iniciado) también funciona.
        let _ = estado();
    }

    /// Extra: FreeSync solo se lee; sin AMD dice «no disponible» y no se cae.
    #[test]
    fn leer_freesync_no_cambia_nada() {
        match freesync() {
            Ok(v) => {
                for p in &v {
                    eprintln!("FreeSync: {p:?}");
                }
            }
            Err(Fallo::NoDisponible(e)) => eprintln!("FreeSync not available: {e}"),
            Err(e) => panic!("{e}"),
        }
    }

    /// Escribe en el driver el mismo valor que ya tiene (prueba SetEnabled sin cambiar nada).
    /// A mano: `cargo test -p chiaki-captura --lib afmf -- --ignored`.
    #[test]
    #[ignore = "escribe en el driver de AMD (el mismo valor que tiene)"]
    fn poner_el_mismo_valor() {
        let antes = estado().expect("AFMF");
        assert!(antes.soportado);
        poner(antes.encendido).expect("SetEnabled");
        assert_eq!(estado().expect("AFMF"), antes);
    }
}
