// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Envoltorio mínimo del runtime AMD AMF (`amfrt64.dll`, viene con el driver Radeon) para usar,
//! sobre el **mismo** `ID3D11Device` de la app (sin copias entre dispositivos), dos componentes:
//!
//! - [`VideoSr`]: el HQScaler de AMF con el algoritmo VideoSR (la respuesta de AMD a RTX VSR):
//!   reescalado con detección de bordes + nitidez.
//! - [`Frc`]: FRC (*frame rate conversion*), genera el cuadro intermedio entre dos cuadros.
//!
//! La API pública no usa el crate `windows`: recibe y devuelve punteros COM crudos
//! (`*mut c_void`) a `ID3D11Device` / `ID3D11Texture2D`. Con `windows` se convierten con
//! `Interface::as_raw()` y `Interface::from_raw_borrowed()`.
//!
//! ```no_run
//! # use core::ffi::c_void;
//! # fn ejemplo(device: *mut c_void, cuadro: *mut c_void) -> Result<(), chiaki_amf::Error> {
//! use chiaki_amf::{Amf, Formato, VideoSr};
//! // SAFETY: `device` es un ID3D11Device vivo y solo este hilo usa su contexto inmediato.
//! let amf = unsafe { Amf::cargar(device)? };
//! let mut sr = VideoSr::nuevo(&amf, Formato::Bgra, (960, 540), (1920, 1080), 0.5)?;
//! let salida = unsafe { sr.procesar(cuadro)? }; // ID3D11Texture2D 1920×1080 propio
//! let _tex: *mut c_void = salida.as_raw();
//! # Ok(()) }
//! ```
//!
//! # Hilos y contexto inmediato
//! AMF encola su trabajo en el **contexto inmediato** del dispositivo. Las llamadas que tocan la
//! GPU ([`VideoSr::procesar`], [`Frc::enviar`], [`Frc::intermedio`]) deben hacerse desde el hilo
//! que usa ese contexto, o con el dispositivo protegido con `ID3D11Multithread`. Como el trabajo
//! queda en el mismo contexto inmediato, la app puede usar la textura de salida enseguida: D3D11
//! ordena los comandos sin esperas explícitas.
//!
//! # Requisitos y límites
//! - Windows x64 con GPU Radeon y driver que instale `amfrt64.dll`. Probado con el runtime
//!   1.5.3 en una RX 9060 XT (RDNA4); AMD no publica la generación mínima de HQScaler/FRC, y en
//!   GPU más viejas puede fallar `Init` (sale como [`Error::Amf`], nunca en pánico).
//! - Formatos: BGRA, RGBA y NV12 (`*_UNORM`; sin sRGB ni *typeless*). Entrada y salida van en el
//!   mismo formato. VideoSR 1.1 solo con BGRA/RGBA; NV12 usa VideoSR 1.0 (sin probar en GPU).
//! - Los nombres de propiedades y enums vienen de las cabeceras oficiales de AMF v1.5.3 (ver
//!   `sys.rs`).

#![warn(missing_docs)]

mod d3d;
mod error;
mod frc;
pub mod ritmo;
mod sys;
mod videosr;

use core::ffi::c_void;
use core::ptr::{self, NonNull};
use std::sync::{Arc, Mutex};

pub use error::{descripcion_resultado, nombre_resultado, Error};
pub use frc::Frc;
pub use ritmo::{Paso, Ritmo};
pub use videosr::{AlgoritmoSr, VideoSr};

use error::comprobar;

/// Id PCI de AMD.
const FABRICANTE_AMD: u32 = 0x1002;

/// Formato de las texturas de entrada y salida (AMF no convierte formatos: la salida sale en el
/// mismo formato que la entrada).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Formato {
    /// `DXGI_FORMAT_B8G8R8A8_UNORM`.
    Bgra,
    /// `DXGI_FORMAT_R8G8B8A8_UNORM`.
    Rgba,
    /// `DXGI_FORMAT_NV12` (VideoSR 1.1 no lo admite; se usa VideoSR 1.0).
    Nv12,
}

impl Formato {
    /// `AMF_SURFACE_FORMAT` equivalente.
    pub const fn superficie_amf(self) -> i32 {
        match self {
            Formato::Bgra => sys::AMF_SURFACE_BGRA,
            Formato::Rgba => sys::AMF_SURFACE_RGBA,
            Formato::Nv12 => sys::AMF_SURFACE_NV12,
        }
    }

    /// `DXGI_FORMAT` equivalente.
    pub const fn dxgi(self) -> u32 {
        match self {
            Formato::Bgra => 87,
            Formato::Rgba => 28,
            Formato::Nv12 => 103,
        }
    }

    /// Inverso de [`Formato::dxgi`].
    pub const fn desde_dxgi(dxgi: u32) -> Option<Formato> {
        match dxgi {
            87 => Some(Formato::Bgra),
            28 => Some(Formato::Rgba),
            103 => Some(Formato::Nv12),
            _ => None,
        }
    }
}

// --- Runtime (proceso) ---------------------------------------------------------------------------

/// `amfrt64.dll` cargada y su fábrica. Vive todo el proceso: la fábrica es un singleton del runtime
/// y descargar la DLL con hilos internos de AMF vivos es una fuente conocida de cierres.
struct Runtime {
    _d3dcompiler: Option<libloading::Library>,
    _biblioteca: libloading::Library,
    fabrica: *mut c_void,
    version: u64,
}

// SAFETY: la fábrica de AMF es un singleton de hilo libre (CreateContext/CreateComponent se
// pueden llamar desde cualquier hilo); la DLL no se descarga nunca.
unsafe impl Send for Runtime {}
unsafe impl Sync for Runtime {}

static RUNTIME: Mutex<Option<&'static Runtime>> = Mutex::new(None);

fn runtime() -> Result<&'static Runtime, Error> {
    let mut guardado = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(r) = *guardado {
        return Ok(r);
    }
    let r: &'static Runtime = Box::leak(Box::new(cargar_runtime()?));
    *guardado = Some(r);
    Ok(r)
}

#[cfg(windows)]
fn directorio_sistema() -> std::path::PathBuf {
    use std::os::windows::ffi::OsStringExt;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemDirectoryW(buffer: *mut u16, tamano: u32) -> u32;
    }
    let mut buf = [0u16; 512];
    // SAFETY: búfer válido del tamaño indicado.
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n > 0 && n < buf.len() {
        return std::ffi::OsString::from_wide(&buf[..n]).into();
    }
    let raiz = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    std::path::PathBuf::from(raiz).join("System32")
}

#[cfg(windows)]
fn cargar_runtime() -> Result<Runtime, Error> {
    use libloading::os::windows::{
        Library, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
    };

    let sistema = directorio_sistema();
    // AMF carga d3dcompiler_47.dll por nombre; si hay una copia vieja junto al .exe, Init falla.
    // Con la de System32 ya cargada, el cargador reutiliza esa.
    // SAFETY: DLL del sistema; su inicialización no tiene requisitos.
    let d3dcompiler = unsafe { libloading::Library::new(sistema.join("d3dcompiler_47.dll")) }.ok();

    let ruta = sistema.join("amfrt64.dll");
    // SAFETY: es el runtime del driver; su DllMain no tiene requisitos. Las dependencias
    // estáticas se buscan solo en su carpeta y en System32, nunca junto al .exe.
    let biblioteca: libloading::Library = unsafe {
        Library::load_with_flags(
            &ruta,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    }
    .map_err(|e| Error::RuntimeNoDisponible(format!("{}: {e}", ruta.display())))?
    .into();

    // SAFETY: firmas de Factory.h (AMFQueryVersion_Fn / AMFInit_Fn).
    let (consultar_version, iniciar) = unsafe {
        let v = biblioteca
            .get::<sys::AmfQueryVersionFn>(sys::AMF_QUERY_VERSION_FUNCTION_NAME)
            .map_err(|_| Error::SimboloFaltante("AMFQueryVersion"))?;
        let i = biblioteca
            .get::<sys::AmfInitFn>(sys::AMF_INIT_FUNCTION_NAME)
            .map_err(|_| Error::SimboloFaltante("AMFInit"))?;
        (*v, *i)
    };

    let mut version = 0u64;
    // SAFETY: puntero de salida válido.
    comprobar("AMFQueryVersion", unsafe {
        consultar_version(&mut version)
    })?;

    // Pedimos la versión de nuestras cabeceras, o la del runtime si es más vieja.
    let pedida = version.min(sys::AMF_FULL_VERSION);
    let mut fabrica = ptr::null_mut();
    // SAFETY: puntero de salida válido.
    comprobar("AMFInit", unsafe { iniciar(pedida, &mut fabrica) })?;
    if fabrica.is_null() {
        return Err(Error::amf("AMFInit", sys::AMF_FAIL));
    }
    Ok(Runtime {
        _d3dcompiler: d3dcompiler,
        _biblioteca: biblioteca,
        fabrica,
        version,
    })
}

#[cfg(not(windows))]
fn cargar_runtime() -> Result<Runtime, Error> {
    Err(Error::RuntimeNoDisponible(
        "this crate only implements AMF over D3D11 on Windows".into(),
    ))
}

// --- Objetos AMF propios -------------------------------------------------------------------------

/// Puntero propio a un objeto que hereda de `AMFInterface` (Release al soltarlo).
pub(crate) struct Objeto(NonNull<c_void>);

// SAFETY: los objetos AMF cuentan referencias con atómicos; moverlos de hilo es válido. El uso
// concurrente de cada componente lo impide `&mut self` en la API pública.
unsafe impl Send for Objeto {}
unsafe impl Sync for Objeto {}

impl Objeto {
    /// Toma posesión de una referencia ya contada (lo que devuelven Create*/QueryOutput).
    pub(crate) fn tomar(p: *mut c_void) -> Option<Self> {
        NonNull::new(p).map(Objeto)
    }

    pub(crate) fn raw(&self) -> *mut c_void {
        self.0.as_ptr()
    }

    /// # Safety
    /// La vtable real del objeto debe empezar con la disposición `V`.
    pub(crate) unsafe fn tabla<V>(&self) -> &V {
        // SAFETY: lo garantiza quien llama.
        unsafe { sys::vtbl::<V>(self.raw()) }
    }

    /// `AMFPropertyStorage::SetProperty`.
    pub(crate) fn poner(&self, nombre: sys::Nombre, valor: sys::Variante) -> Result<(), Error> {
        // SAFETY: todo objeto AMF con propiedades empieza con `ConPropiedadesVtbl`; el nombre es
        // UTF-16 terminado en cero (constantes de `sys`).
        let r = unsafe {
            (self
                .tabla::<sys::ConPropiedadesVtbl>()
                .propiedades
                .set_property)(self.raw(), nombre.ancho.as_ptr(), valor)
        };
        propiedad(nombre, r)
    }

    /// `AMFPropertyStorage::GetProperty`, solo para valores sin memoria propia (enteros...).
    pub(crate) fn leer(&self, nombre: sys::Nombre) -> Result<sys::Variante, Error> {
        let mut valor = sys::Variante::VACIA;
        // SAFETY: como en `poner`; el valor de salida es una variante válida.
        let r = unsafe {
            (self
                .tabla::<sys::ConPropiedadesVtbl>()
                .propiedades
                .get_property)(self.raw(), nombre.ancho.as_ptr(), &mut valor)
        };
        propiedad(nombre, r)?;
        Ok(valor)
    }
}

fn propiedad(nombre: sys::Nombre, codigo: i32) -> Result<(), Error> {
    if codigo == sys::AMF_OK {
        Ok(())
    } else {
        Err(Error::Propiedad {
            nombre: nombre.texto,
            codigo,
        })
    }
}

impl Drop for Objeto {
    fn drop(&mut self) {
        // SAFETY: tenemos una referencia propia sobre un AMFInterface válido.
        unsafe { (self.tabla::<sys::InterfazVtbl>().release)(self.raw()) };
    }
}

/// Contexto AMF inicializado sobre el dispositivo del llamador. Lo comparten [`Amf`], los
/// componentes y las texturas de salida, para que nada se libere antes de tiempo.
pub(crate) struct Contexto {
    objeto: Objeto,
    /// `ID3D11Device` canónico (propio).
    dispositivo: d3d::Com,
    runtime: &'static Runtime,
}

impl Contexto {
    fn tabla(&self) -> &sys::ContextoVtbl {
        // SAFETY: es un AMFContext.
        unsafe { self.objeto.tabla::<sys::ContextoVtbl>() }
    }

    /// Crea un componente (`AMFFactory::CreateComponent`).
    pub(crate) fn componente(&self, id: sys::Nombre) -> Result<Objeto, Error> {
        let mut p = ptr::null_mut();
        // SAFETY: fábrica y contexto válidos; `id` es UTF-16 terminado en cero.
        let r = unsafe {
            (sys::vtbl::<sys::FabricaVtbl>(self.runtime.fabrica).create_component)(
                self.runtime.fabrica,
                self.objeto.raw(),
                id.ancho.as_ptr(),
                &mut p,
            )
        };
        comprobar("CreateComponent", r)?;
        Objeto::tomar(p).ok_or(Error::amf("CreateComponent", sys::AMF_FAIL))
    }

    /// Envuelve una textura del llamador en un `AMFSurface` tras validar formato, tamaño y
    /// dispositivo.
    ///
    /// # Safety
    /// `textura` debe ser nulo o un objeto COM válido.
    pub(crate) unsafe fn superficie_de(
        &self,
        textura: *mut c_void,
        formato: Formato,
        tamano: (u32, u32),
    ) -> Result<Objeto, Error> {
        // SAFETY: lo garantiza quien llama.
        let info = unsafe { d3d::info_textura(textura) }
            .ok_or(Error::PunteroInvalido("an ID3D11Texture2D"))?;
        let d = info.desc;
        if info.dispositivo != self.dispositivo.raw() {
            return Err(Error::TexturaIncompatible(
                "the texture belongs to another ID3D11Device".into(),
            ));
        }
        if d.formato != formato.dxgi() {
            return Err(Error::TexturaIncompatible(format!(
                "DXGI format {}, expected {} ({formato:?})",
                d.formato,
                formato.dxgi()
            )));
        }
        if (d.ancho, d.alto) != tamano {
            return Err(Error::TexturaIncompatible(format!(
                "size is {}×{}, expected {}×{}",
                d.ancho, d.alto, tamano.0, tamano.1
            )));
        }
        if d.muestras != 1 {
            return Err(Error::TexturaIncompatible("it is multisampled (MSAA)".into()));
        }
        let mut p = ptr::null_mut();
        // SAFETY: contexto válido, textura validada como ID3D11Texture2D de este dispositivo.
        let r = unsafe {
            (self.tabla().create_surface_from_dx11_native)(
                self.objeto.raw(),
                info.textura.raw(),
                &mut p,
                ptr::null_mut(),
            )
        };
        comprobar("CreateSurfaceFromDX11Native", r)?;
        Objeto::tomar(p).ok_or(Error::amf("CreateSurfaceFromDX11Native", sys::AMF_FAIL))
    }
}

impl Drop for Contexto {
    fn drop(&mut self) {
        // SAFETY: contexto válido; Terminate antes del Release final, como piden los ejemplos.
        unsafe { (self.tabla().terminate)(self.objeto.raw()) };
    }
}

/// Runtime AMF + contexto inicializado sobre el `ID3D11Device` de la app.
pub struct Amf {
    contexto: Arc<Contexto>,
}

impl Amf {
    /// Carga `%SystemRoot%\System32\amfrt64.dll` (precargando antes el `d3dcompiler_47.dll` del
    /// sistema), comprueba que el dispositivo es de AMD y crea un contexto AMF con
    /// `InitDX11(device, AMF_DX11_1)` (con `AMF_DX11_0` como respaldo).
    ///
    /// Falla con [`Error::RuntimeNoDisponible`] si no hay driver AMD, y con [`Error::NoEsAmd`] si
    /// el dispositivo es de otra marca (p. ej. la iGPU Intel o una NVIDIA): nunca entra en pánico.
    ///
    /// # Safety
    /// `device` debe ser nulo o un `ID3D11Device` (o derivado) válido. AMF usará su contexto
    /// inmediato: mientras vivan este `Amf` y lo que salga de él ([`VideoSr`], [`Frc`],
    /// [`Textura`]), quien llama garantiza que sus llamadas y sus `Drop` no se solapan con otros
    /// usos del contexto inmediato en otros hilos (mismo hilo, o `ID3D11Multithread`). Ver la
    /// sección de hilos en la documentación del crate.
    pub unsafe fn cargar(device: *mut c_void) -> Result<Amf, Error> {
        // SAFETY: lo garantiza quien llama.
        let dispositivo = unsafe { d3d::dispositivo_d3d11(device) }
            .ok_or(Error::PunteroInvalido("an ID3D11Device"))?;
        // SAFETY: `dispositivo` es un ID3D11Device válido.
        let fabricante = unsafe { d3d::fabricante(dispositivo.raw()) }
            .ok_or(Error::PunteroInvalido("an ID3D11Device with a DXGI adapter"))?;
        if fabricante != FABRICANTE_AMD {
            return Err(Error::NoEsAmd { fabricante });
        }

        let runtime = runtime()?;
        let mut p = ptr::null_mut();
        // SAFETY: fábrica válida; puntero de salida válido.
        let r = unsafe {
            (sys::vtbl::<sys::FabricaVtbl>(runtime.fabrica).create_context)(runtime.fabrica, &mut p)
        };
        comprobar("CreateContext", r)?;
        let objeto = Objeto::tomar(p).ok_or(Error::amf("CreateContext", sys::AMF_FAIL))?;
        let contexto = Contexto {
            objeto,
            dispositivo,
            runtime,
        };
        let iniciar = contexto.tabla().init_dx11;
        // SAFETY: contexto AMF válido y dispositivo D3D11 válido.
        let mut r = unsafe {
            iniciar(
                contexto.objeto.raw(),
                contexto.dispositivo.raw(),
                sys::AMF_DX11_1,
            )
        };
        if r != sys::AMF_OK {
            // SAFETY: igual que arriba.
            r = unsafe {
                iniciar(
                    contexto.objeto.raw(),
                    contexto.dispositivo.raw(),
                    sys::AMF_DX11_0,
                )
            };
        }
        comprobar("InitDX11", r)?;
        Ok(Amf {
            contexto: Arc::new(contexto),
        })
    }

    /// Versión del runtime instalado (major, minor, release, build), p. ej. (1, 5, 3, 0).
    pub fn version(&self) -> (u16, u16, u16, u16) {
        sys::partes_version(self.contexto.runtime.version)
    }

    pub(crate) fn contexto(&self) -> &Arc<Contexto> {
        &self.contexto
    }
}

impl std::fmt::Debug for Amf {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (a, b, c, d) = self.version();
        write!(f, "Amf {{ runtime: {a}.{b}.{c}.{d} }}")
    }
}

// --- Texturas de salida --------------------------------------------------------------------------

/// Textura de salida de AMF: un `ID3D11Texture2D` propio (AddRef al crearla, Release al
/// soltarla) del mismo dispositivo. Mantiene vivo el `AMFSurface` que la respalda, así AMF no la
/// recicla para otro cuadro mientras exista. Suéltala cuando ya no la uses: si se retienen
/// muchas, AMF no falla pero crea superficies nuevas (unos 8 MB de VRAM cada una a 1080p BGRA).
///
/// Con el runtime 1.5.3 la textura es de una sola capa, con el formato de la entrada,
/// `BIND_SHADER_RESOURCE | BIND_RENDER_TARGET | BIND_UNORDERED_ACCESS` y `MISC_SHARED`: se le
/// puede crear un SRV o copiarla directamente.
pub struct Textura {
    textura: d3d::Com,
    _superficie: Objeto,
    _contexto: Arc<Contexto>,
    ancho: u32,
    alto: u32,
}

impl Textura {
    /// Convierte un `AMFData*` de `QueryOutput` (referencia propia) en textura.
    pub(crate) fn desde_salida(dato: Objeto, contexto: &Arc<Contexto>) -> Result<Textura, Error> {
        let mut p = ptr::null_mut();
        // SAFETY: `dato` es un AMFData válido; QueryInterface con IID de AMFSurface.
        let r = unsafe {
            (dato.tabla::<sys::InterfazVtbl>().query_interface)(
                dato.raw(),
                &sys::IID_AMF_SURFACE,
                &mut p,
            )
        };
        comprobar("QueryInterface(AMFSurface)", r)?;
        let superficie =
            Objeto::tomar(p).ok_or(Error::amf("QueryInterface(AMFSurface)", sys::AMF_FAIL))?;
        drop(dato);
        // SAFETY: `superficie` es un AMFSurface; el plano 0 vive mientras ella viva.
        unsafe {
            let tabla = superficie.tabla::<sys::SuperficieVtbl>();
            if (tabla.get_planes_count)(superficie.raw()) == 0 {
                return Err(Error::amf("GetPlanesCount", sys::AMF_FAIL));
            }
            let plano = (tabla.get_plane_at)(superficie.raw(), 0);
            if plano.is_null() {
                return Err(Error::amf("GetPlaneAt", sys::AMF_FAIL));
            }
            let tp = sys::vtbl::<sys::PlanoVtbl>(plano);
            let nativo = (tp.get_native)(plano);
            if nativo.is_null() {
                return Err(Error::amf("GetNative", sys::AMF_FAIL));
            }
            let ancho = (tp.get_width)(plano).max(0) as u32;
            let alto = (tp.get_height)(plano).max(0) as u32;
            Ok(Textura {
                textura: d3d::Com::con_add_ref(nativo),
                _superficie: superficie,
                _contexto: Arc::clone(contexto),
                ancho,
                alto,
            })
        }
    }

    /// El `ID3D11Texture2D*` (prestado: no hace AddRef; vale mientras viva `self`).
    pub fn as_raw(&self) -> *mut c_void {
        self.textura.raw()
    }

    /// Ancho y alto en píxeles.
    pub fn tamano(&self) -> (u32, u32) {
        (self.ancho, self.alto)
    }
}

impl std::fmt::Debug for Textura {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Textura {{ {:p}, {}×{} }}",
            self.as_raw(),
            self.ancho,
            self.alto
        )
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn formatos_amf_y_dxgi() {
        assert_eq!(Formato::Bgra.superficie_amf(), 3);
        assert_eq!(Formato::Rgba.superficie_amf(), 5);
        assert_eq!(Formato::Nv12.superficie_amf(), 1);
        for f in [Formato::Bgra, Formato::Rgba, Formato::Nv12] {
            assert_eq!(Formato::desde_dxgi(f.dxgi()), Some(f));
        }
        assert_eq!(Formato::desde_dxgi(91), None); // B8G8R8A8_UNORM_SRGB
    }

    #[test]
    fn cargar_con_puntero_nulo_falla_sin_panico() {
        // SAFETY: nulo está permitido por el contrato.
        let r = unsafe { Amf::cargar(ptr::null_mut()) };
        assert!(matches!(r, Err(Error::PunteroInvalido(_))), "{r:?}");
    }
}
