// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: módulo nuevo de Axolot.
//! **Intel XeSS Super Resolution** sobre D3D12, como otro motor del escalado: recibe lo mismo
//! que FSR ([`Entradas`]: el RGB, los vectores del flujo óptico propio en píxeles de entrada y la
//! profundidad en cero) y escribe la misma salida. Funciona en cualquier GPU con Shader Model 6.4:
//! en Intel Arc usa sus núcleos XMX; en AMD y NVIDIA, DP4a.
//!
//! `libxess.dll` (firmada por Intel, licencia «Intel Simplified Software License») no viene con
//! Axolot: se baja del GitHub oficial de Intel junto a su licencia ([`crate::sdk::XESS`], commit y
//! SHA-256 fijos) y se carga solo desde esa carpeta. La API (C, `xess.h` y `xess_d3d12.h` del
//! SDK 3.0.2) se carga en tiempo de ejecución, como la de FSR.

use core::ffi::{c_char, c_void};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use windows::Win32::Graphics::Direct3D12::{ID3D12Device, ID3D12GraphicsCommandList};
use windows::core::Interface;

use crate::fsr::Entradas;

/// `xess_context_handle_t`.
type Contexto = *mut c_void;

/// `xess_2d_t` / `xess_coord_t`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dos {
    pub x: u32,
    pub y: u32,
}

/// `xess_version_t`.
#[repr(C)]
#[derive(Default)]
struct VersionX {
    mayor: u16,
    menor: u16,
    parche: u16,
    reservado: u16,
}

/// `xess_properties_t`.
#[repr(C)]
#[derive(Default)]
struct Propiedades {
    descriptores: u32,
    heap_buffer: u64,
    heap_textura: u64,
}

/// `xess_d3d12_init_params_t` (empaquetado a 8, como el `repr(C)` de estos campos).
#[repr(C)]
struct Init {
    salida: Dos,
    calidad: i32,
    banderas: u32,
    nodo_creacion: u32,
    nodo_visible: u32,
    heap_buffer: *mut c_void,
    offset_buffer: u64,
    heap_textura: *mut c_void,
    offset_textura: u64,
    biblioteca_pipelines: *mut c_void,
}

/// `xess_d3d12_execute_params_t`.
#[repr(C)]
struct Ejecutar {
    color: *mut c_void,
    velocidad: *mut c_void,
    profundidad: *mut c_void,
    exposicion: *mut c_void,
    mascara: *mut c_void,
    salida: *mut c_void,
    jitter_x: f32,
    jitter_y: f32,
    escala_exposicion: f32,
    reiniciar: u32,
    ancho: u32,
    alto: u32,
    base_color: Dos,
    base_vectores: Dos,
    base_profundidad: Dos,
    base_mascara: Dos,
    reservado: Dos,
    base_salida: Dos,
    heap: *mut c_void,
    offset_heap: u32,
}

// Los tamaños de los encabezados de Intel (x64).
const _: () = assert!(size_of::<Init>() == 64);
const _: () = assert!(size_of::<Ejecutar>() == 136);
const _: () = assert!(size_of::<Propiedades>() == 24);

/// `xess_init_flags_t` que se usan.
const PROFUNDIDAD_INVERTIDA: u32 = 1 << 1;
const COLOR_LDR: u32 = 1 << 6;

/// `XESS_LOGGING_LEVEL_WARNING`.
const REGISTRO_AVISOS: i32 = 2;

/// Calidades de XeSS (`xess_quality_settings_t`) con su nombre para el registro.
pub const CALIDADES: [(i32, &str); 7] = [
    (106, "native AA"),
    (105, "ultra quality plus"),
    (104, "ultra quality"),
    (103, "quality"),
    (102, "balanced"),
    (101, "performance"),
    (100, "ultra performance"),
];

type FnVersion = unsafe extern "C" fn(*mut VersionX) -> i32;
type FnCrear = unsafe extern "C" fn(*mut c_void, *mut Contexto) -> i32;
type FnInit = unsafe extern "C" fn(Contexto, *const Init) -> i32;
type FnEjecutar = unsafe extern "C" fn(Contexto, *mut c_void, *const Ejecutar) -> i32;
type FnDestruir = unsafe extern "C" fn(Contexto) -> i32;
type FnOptima = unsafe extern "C" fn(Contexto, *const Dos, i32, *mut Dos, *mut Dos, *mut Dos) -> i32;
type FnPropiedades = unsafe extern "C" fn(Contexto, *const Dos, *mut Propiedades) -> i32;
type FnEscala = unsafe extern "C" fn(Contexto, f32, f32) -> i32;
type FnRegistro =
    unsafe extern "C" fn(Contexto, i32, Option<unsafe extern "C" fn(*const c_char, i32)>) -> i32;

/// Nombre de un `xess_result_t` (para el registro).
pub fn nombre_resultado(r: i32) -> &'static str {
    match r {
        0 => "success",
        1 => "warning: nonexisting folder",
        2 => "warning: old driver",
        -1 => "unsupported device",
        -2 => "unsupported driver",
        -3 => "uninitialized",
        -4 => "invalid argument",
        -5 => "device out of memory",
        -6 => "device error",
        -7 => "not implemented",
        -8 => "invalid context",
        -9 => "operation in progress",
        -10 => "unsupported",
        -11 => "can't load library",
        -12 => "wrong call order",
        _ => "unknown error",
    }
}

/// Los avisos de XeSS van al registro de Axolot.
unsafe extern "C" fn registrar(mensaje: *const c_char, nivel: i32) {
    if mensaje.is_null() {
        return;
    }
    // SAFETY: cadena terminada en cero que da XeSS durante la llamada.
    let m = unsafe { std::ffi::CStr::from_ptr(mensaje) }.to_string_lossy();
    if nivel >= 3 {
        tracing::warn!("upscale: XeSS: {m}");
    } else {
        tracing::debug!("upscale: XeSS: {m}");
    }
}

/// `libxess.dll` cargada (una vez por ruta; no se descarga).
pub struct Biblioteca {
    ruta: PathBuf,
    fn_version: FnVersion,
    crear: FnCrear,
    init: FnInit,
    ejecutar: FnEjecutar,
    destruir: FnDestruir,
    optima: FnOptima,
    propiedades: FnPropiedades,
    escala_velocidad: FnEscala,
    registro: FnRegistro,
}

static CARGADAS: Mutex<Vec<&'static Biblioteca>> = Mutex::new(Vec::new());

impl Biblioteca {
    /// `libxess.dll` en `ruta` (la que bajó y comprobó [`crate::sdk::XESS`]).
    pub fn de_ruta(ruta: &Path) -> Result<&'static Biblioteca, String> {
        let mut g = CARGADAS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(b) = g.iter().find(|b| b.ruta == ruta) {
            return Ok(b);
        }
        let b: &'static Biblioteca = Box::leak(Box::new(Biblioteca::cargar(ruta)?));
        g.push(b);
        Ok(b)
    }

    fn cargar(ruta: &Path) -> Result<Biblioteca, String> {
        if !ruta.is_file() {
            return Err(format!("{} not found", ruta.display()));
        }
        use libloading::os::windows::{
            Library, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
        };
        // SAFETY: DLL firmada por Intel y comprobada (tamaño y SHA-256); sus dependencias se
        // buscan solo en su carpeta y en System32.
        let lib = unsafe {
            Library::load_with_flags(
                ruta,
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        }
        .map_err(|e| format!("{}: {e}", ruta.display()))?;
        // SAFETY: firmas de `xess.h` y `xess_d3d12.h`; la DLL no se descarga (se olvida `lib`).
        let b = unsafe {
            macro_rules! funcion {
                ($t:ty, $n:literal) => {
                    *lib.get::<$t>(concat!($n, "\0").as_bytes())
                        .map_err(|e| format!("{}: {e}", $n))?
                };
            }
            Biblioteca {
                ruta: ruta.to_owned(),
                fn_version: funcion!(FnVersion, "xessGetVersion"),
                crear: funcion!(FnCrear, "xessD3D12CreateContext"),
                init: funcion!(FnInit, "xessD3D12Init"),
                ejecutar: funcion!(FnEjecutar, "xessD3D12Execute"),
                destruir: funcion!(FnDestruir, "xessDestroyContext"),
                optima: funcion!(FnOptima, "xessGetOptimalInputResolution"),
                propiedades: funcion!(FnPropiedades, "xessGetProperties"),
                escala_velocidad: funcion!(FnEscala, "xessSetVelocityScale"),
                registro: funcion!(FnRegistro, "xessSetLoggingCallback"),
            }
        };
        std::mem::forget(lib);
        Ok(b)
    }

    /// Versión de XeSS Super Resolution («2.1.1»).
    pub fn version(&self) -> String {
        let mut v = VersionX::default();
        // SAFETY: escribe en una estructura propia.
        if unsafe { (self.fn_version)(&mut v) } == 0 {
            format!("{}.{}.{}", v.mayor, v.menor, v.parche)
        } else {
            "?".into()
        }
    }
}

/// La calidad de XeSS para escalar `entrada` (los rangos que da XeSS para cada calidad: óptima,
/// mínima y máxima): la que acepta ese tamaño con la óptima más cercana. `None` si ninguna.
pub fn elegir_calidad(rangos: &[(i32, Dos, Dos, Dos)], entrada: (u32, u32)) -> Option<i32> {
    rangos
        .iter()
        .filter(|(_, _, min, max)| {
            (min.x..=max.x).contains(&entrada.0) && (min.y..=max.y).contains(&entrada.1)
        })
        .min_by_key(|(_, opt, _, _)| {
            i64::from(opt.x).abs_diff(i64::from(entrada.0))
                + i64::from(opt.y).abs_diff(i64::from(entrada.1))
        })
        .map(|(q, _, _, _)| *q)
}

/// Signo de los vectores para XeSS: los del flujo óptico propio apuntan como los de FSR. Medido
/// con `examples/medir_escalado.rs --calidad` (con el signo contrario, el paneo pierde nitidez).
pub const SIGNO_VECTORES: f32 = 1.0;

/// Un contexto de XeSS Super Resolution de `entrada` a `salida` píxeles.
pub struct Xess {
    lib: &'static Biblioteca,
    contexto: Contexto,
    /// «XeSS 2.1.1 (ultra quality plus)».
    pub version: String,
    pub entrada: (u32, u32),
    pub salida: (u32, u32),
    /// Memoria temporal que pide (bytes).
    pub memoria: Option<u64>,
}

// SAFETY: el contexto de XeSS se usa desde un solo hilo a la vez (`&mut self`).
unsafe impl Send for Xess {}

impl Xess {
    /// Crea el contexto en `disp` y lo prepara (compila sus shaders: tarda la primera vez).
    pub fn nuevo(
        lib: &'static Biblioteca,
        disp: &ID3D12Device,
        entrada: (u32, u32),
        salida: (u32, u32),
    ) -> Result<Xess, String> {
        Xess::nuevo_con_signo(lib, disp, entrada, salida, SIGNO_VECTORES)
    }

    /// Como [`Xess::nuevo`], con el signo de los vectores a mano (para medirlo).
    pub fn nuevo_con_signo(
        lib: &'static Biblioteca,
        disp: &ID3D12Device,
        entrada: (u32, u32),
        salida: (u32, u32),
        signo: f32,
    ) -> Result<Xess, String> {
        let mut contexto: Contexto = core::ptr::null_mut();
        // SAFETY: dispositivo vivo; la salida es un puntero propio.
        let r = unsafe { (lib.crear)(disp.as_raw(), &mut contexto) };
        if r < 0 || contexto.is_null() {
            return Err(format!("xessD3D12CreateContext: {} ({r})", nombre_resultado(r)));
        }
        if r > 0 {
            tracing::info!("upscale: XeSS: {}", nombre_resultado(r));
        }
        // Desde acá, `Drop` destruye el contexto si algo falla.
        let mut x = Xess {
            lib,
            contexto,
            version: format!("XeSS {}", lib.version()),
            entrada,
            salida,
            memoria: None,
        };
        // SAFETY: contexto propio; la función vive mientras la DLL (nunca se descarga).
        unsafe { (lib.registro)(contexto, REGISTRO_AVISOS, Some(registrar)) };
        let tam = Dos {
            x: salida.0,
            y: salida.1,
        };
        let rangos: Vec<(i32, Dos, Dos, Dos)> = CALIDADES
            .iter()
            .filter_map(|&(q, _)| {
                let (mut opt, mut min, mut max) = (Dos::default(), Dos::default(), Dos::default());
                // SAFETY: contexto propio; salidas propias.
                let r = unsafe { (lib.optima)(contexto, &tam, q, &mut opt, &mut min, &mut max) };
                (r == 0).then_some((q, opt, min, max))
            })
            .collect();
        let calidad = elegir_calidad(&rangos, entrada).ok_or_else(|| {
            format!(
                "no XeSS quality takes {}×{} → {}×{} ({})",
                entrada.0,
                entrada.1,
                salida.0,
                salida.1,
                rangos
                    .iter()
                    .map(|(q, _, mn, mx)| format!("{q}: {}×{}–{}×{}", mn.x, mn.y, mx.x, mx.y))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })?;
        let init = Init {
            salida: tam,
            calidad,
            // Video de 8 bits sin cámara: color LDR y profundidad en cero (lejos, invertida).
            banderas: COLOR_LDR | PROFUNDIDAD_INVERTIDA,
            nodo_creacion: 1,
            nodo_visible: 1,
            heap_buffer: core::ptr::null_mut(),
            offset_buffer: 0,
            heap_textura: core::ptr::null_mut(),
            offset_textura: 0,
            biblioteca_pipelines: core::ptr::null_mut(),
        };
        // SAFETY: contexto propio; parámetros que viven durante la llamada.
        let r = unsafe { (lib.init)(contexto, &init) };
        if r < 0 {
            return Err(format!("xessD3D12Init: {} ({r})", nombre_resultado(r)));
        }
        // SAFETY: contexto ya iniciado.
        let r = unsafe { (lib.escala_velocidad)(contexto, signo, signo) };
        if r < 0 {
            return Err(format!("xessSetVelocityScale: {}", nombre_resultado(r)));
        }
        let mut p = Propiedades::default();
        // SAFETY: como arriba; salida propia.
        if unsafe { (lib.propiedades)(contexto, &tam, &mut p) } == 0 {
            x.memoria = Some(p.heap_buffer + p.heap_textura);
        }
        let nombre = CALIDADES
            .iter()
            .find(|(q, _)| *q == calidad)
            .map_or("?", |(_, n)| n);
        x.version = format!("{} ({nombre})", x.version);
        tracing::info!(
            "upscale: {} {}×{} → {}×{} ({} MB)",
            x.version,
            entrada.0,
            entrada.1,
            salida.0,
            salida.1,
            x.memoria.map_or(0, |b| b / (1024 * 1024))
        );
        Ok(x)
    }

    /// Graba el escalado del cuadro en `lista`. Los recursos tienen que estar en
    /// `NON_PIXEL_SHADER_RESOURCE` (entradas) y `UNORDERED_ACCESS` (salida).
    pub fn grabar(
        &mut self,
        lista: &ID3D12GraphicsCommandList,
        e: &Entradas,
        reiniciar: bool,
    ) -> Result<(), String> {
        let p = Ejecutar {
            color: e.color.as_raw(),
            velocidad: e.vectores.as_raw(),
            profundidad: e.profundidad.as_raw(),
            exposicion: core::ptr::null_mut(),
            mascara: core::ptr::null_mut(),
            salida: e.salida.as_raw(),
            // Sin cámara: sin jitter (una capturadora no lo da).
            jitter_x: 0.0,
            jitter_y: 0.0,
            escala_exposicion: 1.0,
            reiniciar: u32::from(reiniciar),
            ancho: self.entrada.0,
            alto: self.entrada.1,
            base_color: Dos::default(),
            base_vectores: Dos::default(),
            base_profundidad: Dos::default(),
            base_mascara: Dos::default(),
            reservado: Dos::default(),
            base_salida: Dos::default(),
            heap: core::ptr::null_mut(),
            offset_heap: 0,
        };
        // SAFETY: contexto propio; recursos vivos en los estados declarados; la lista está
        // abierta para grabar.
        let r = unsafe { (self.lib.ejecutar)(self.contexto, lista.as_raw(), &p) };
        if r < 0 {
            return Err(format!("xessD3D12Execute: {} ({r})", nombre_resultado(r)));
        }
        Ok(())
    }
}

impl Drop for Xess {
    /// Quien lo suelta tiene que haber esperado a que la GPU termine sus despachos.
    fn drop(&mut self) {
        // SAFETY: contexto propio, se destruye una vez.
        let r = unsafe { (self.lib.destruir)(self.contexto) };
        if r < 0 {
            tracing::warn!("upscale: xessDestroyContext: {}", nombre_resultado(r));
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn d(x: u32, y: u32) -> Dos {
        Dos { x, y }
    }

    #[test]
    fn calidad_para_el_tamano() {
        // Rangos como los de XeSS para una salida de 2560×1440.
        let rangos = [
            (106, d(2560, 1440), d(2560, 1440), d(2560, 1440)),
            (105, d(1969, 1108), d(1600, 900), d(2560, 1440)),
            (104, d(1706, 960), d(1422, 800), d(2560, 1440)),
            (102, d(1280, 720), d(1066, 600), d(2560, 1440)),
        ];
        // 1080p → 1440p: la de óptima más cercana que lo acepta.
        assert_eq!(elegir_calidad(&rangos, (1920, 1080)), Some(105));
        assert_eq!(elegir_calidad(&rangos, (1280, 720)), Some(102));
        assert_eq!(elegir_calidad(&rangos, (2560, 1440)), Some(106));
        // Más chico que todos los mínimos: ninguna.
        assert_eq!(elegir_calidad(&rangos, (640, 360)), None);
        assert_eq!(elegir_calidad(&[], (1920, 1080)), None);
    }

    #[test]
    fn nombres_de_resultados() {
        assert_eq!(nombre_resultado(0), "success");
        assert_eq!(nombre_resultado(-1), "unsupported device");
        assert_eq!(nombre_resultado(-99), "unknown error");
    }
}
