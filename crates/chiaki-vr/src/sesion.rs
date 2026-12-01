//! La sesión de OpenXR (Windows, D3D11). Ver docs/VR.md.
//!
//! - El runtime se carga desde su manifiesto y se negocia con `xrNegotiateLoaderRuntimeInterface`
//!   (lo mismo que hace el loader de Khronos, sin capas de API): no hace falta `openxr_loader.dll`.
//! - El hilo del visor tiene su propio dispositivo D3D11, en la GPU que pide el runtime. El hilo
//!   del video le pasa los cuadros por una textura compartida con «keyed mutex» (clave 0: la
//!   puede escribir el video; clave 1: la puede leer el visor). Ninguno espera al otro: si la
//!   textura está ocupada, el video sigue y el visor repite el último cuadro.
//! - El video va en una capa «quad»: el compositor del visor la pone en el espacio y la corrige
//!   con el movimiento de la cabeza.

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use openxr as xr;
use windows::core::{Interface, HSTRING, PCSTR};
use windows::Win32::Foundation::{FreeLibrary, HANDLE, HMODULE};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_BIND_RENDER_TARGET,
    D3D11_BIND_SHADER_RESOURCE, D3D11_BOX, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_B8G8R8A8_UNORM_SRGB, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIDevice, IDXGIFactory4, IDXGIKeyedMutex, IDXGIResource,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

use crate::{activo, poner_estado, runtime, Estado, Panel};

/// Cada `lanzar` es una vuelta nueva: un hilo viejo que todavía se está cerrando (parar y volver
/// a empezar enseguida) ve que ya no es la suya y termina, sin tocar el estado de la nueva.
static VUELTA: AtomicU64 = AtomicU64::new(0);

/// ¿Sigue pedida esta vuelta?
fn sigue(vuelta: u64) -> bool {
    activo() && VUELTA.load(Ordering::Acquire) == vuelta
}

/// El estado para la interfaz, solo si esta vuelta es la actual.
fn estado_de(vuelta: u64, e: Estado) {
    if VUELTA.load(Ordering::Acquire) == vuelta {
        poner_estado(e);
    }
}

/// Lo que el hilo del video publica para el del visor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Compartida {
    handle: usize,
    ancho: u32,
    alto: u32,
    /// Cambia cada vez que se rehace la textura.
    generacion: u64,
    /// La GPU del video (LUID).
    luid: (u32, i32),
}

static COMPARTIDA: Mutex<Option<Compartida>> = Mutex::new(None);

fn compartida() -> Option<Compartida> {
    *COMPARTIDA.lock().unwrap_or_else(|e| e.into_inner())
}

// ---------------------------------------------------------------------------
// Hilo del video
// ---------------------------------------------------------------------------

struct Local {
    tex: ID3D11Texture2D,
    km: IDXGIKeyedMutex,
    ancho: u32,
    alto: u32,
    device: usize,
}

thread_local! {
    static LOCAL: RefCell<Option<Local>> = const { RefCell::new(None) };
}

/// `AcquireSync` sin esperar: `true` si se tomó (S_OK; WAIT_TIMEOUT y WAIT_ABANDONED son
/// códigos de éxito que `windows` no distingue de S_OK).
fn tomar(km: &IDXGIKeyedMutex, clave: u64) -> bool {
    // SAFETY: llamada directa a la tabla de la interfaz, con el puntero de la misma interfaz.
    let hr = unsafe { (Interface::vtable(km).AcquireSync)(Interface::as_raw(km), clave, 0) };
    hr.0 == 0
}

fn luid_de(device: &ID3D11Device) -> windows::core::Result<(u32, i32)> {
    // SAFETY: interfaces COM válidas del dispositivo del video.
    unsafe {
        let dxgi: IDXGIDevice = device.cast()?;
        let desc = dxgi.GetAdapter()?.GetDesc()?;
        Ok((desc.AdapterLuid.LowPart, desc.AdapterLuid.HighPart))
    }
}

fn crear_local(device: &ID3D11Device, ancho: u32, alto: u32) -> windows::core::Result<(Local, usize)> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: ancho,
        Height: alto,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
        CPUAccessFlags: 0,
        MiscFlags: D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX.0 as u32,
    };
    let mut tex = None;
    // SAFETY: descripción válida; la textura queda en `tex`.
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut tex))? };
    let tex = tex.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?;
    // SAFETY: la textura es compartida (MISC_SHARED_KEYEDMUTEX), así que tiene handle y mutex.
    let (handle, km) = unsafe {
        let res: IDXGIResource = tex.cast()?;
        (res.GetSharedHandle()?, tex.cast::<IDXGIKeyedMutex>()?)
    };
    Ok((Local { tex, km, ancho, alto, device: device.as_raw() as usize }, handle.0 as usize))
}

pub(crate) fn entregar(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    fuente: &ID3D11Texture2D,
    (x, y, ancho, alto): (u32, u32, u32, u32),
) {
    if ancho == 0 || alto == 0 {
        return;
    }
    LOCAL.with(|l| {
        let mut l = l.borrow_mut();
        // También si nadie la publicó todavía en esta vuelta del visor (`lanzar` la borra: la
        // de una vuelta anterior pudo quedar de otro hilo del video que ya no existe).
        let rehacer = compartida().is_none()
            || l.as_ref().is_none_or(|v| {
                v.ancho != ancho || v.alto != alto || v.device != device.as_raw() as usize
            });
        if rehacer {
            *l = None;
            match crear_local(device, ancho, alto).and_then(|(v, h)| Ok((v, h, luid_de(device)?))) {
                Ok((v, handle, luid)) => {
                    let mut c = COMPARTIDA.lock().unwrap_or_else(|e| e.into_inner());
                    let generacion = c.map_or(1, |c| c.generacion + 1);
                    *c = Some(Compartida { handle, ancho, alto, generacion, luid });
                    *l = Some(v);
                }
                Err(e) => {
                    tracing::warn!("vr: could not create the shared frame texture: {e}");
                    return;
                }
            }
        }
        let Some(v) = l.as_ref() else { return };
        if !tomar(&v.km, 0) {
            // El visor todavía la está leyendo: este cuadro no va.
            return;
        }
        let caja = D3D11_BOX { left: x, top: y, front: 0, right: x + ancho, bottom: y + alto, back: 1 };
        // SAFETY: mismo dispositivo y formato (BGRA8); `caja` está dentro de `fuente` (lo
        // asegura `crate::recorte`) y del tamaño de la textura compartida.
        unsafe {
            context.CopySubresourceRegion(&v.tex, 0, 0, 0, 0, fuente, 0, Some(&caja));
            let _ = v.km.ReleaseSync(1);
        }
    });
}

// ---------------------------------------------------------------------------
// Hilo del visor
// ---------------------------------------------------------------------------

pub(crate) fn lanzar(panel: Panel) -> Result<(), String> {
    *COMPARTIDA.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let vuelta = VUELTA.fetch_add(1, Ordering::AcqRel) + 1;
    let runtime = match runtime::detectar() {
        runtime::Deteccion::Listo(r) => r,
        runtime::Deteccion::SinRuntime => return Err("no OpenXR runtime is selected".into()),
        runtime::Deteccion::Roto(e) => return Err(e),
    };
    std::thread::Builder::new()
        .name("axolot-vr".into())
        .spawn(move || {
            tracing::info!("vr: starting with runtime {}", runtime.nombre);
            let resultado = sesion(&runtime, panel, vuelta);
            if let Err(e) = &resultado {
                tracing::warn!("vr: {e}");
            }
            // Solo si nadie volvió a lanzar mientras tanto.
            if VUELTA.load(Ordering::Acquire) == vuelta {
                poner_estado(match resultado {
                    Ok(()) => Estado::Apagado,
                    Err(e) => Estado::Error(e),
                });
                crate::ACTIVO.store(false, Ordering::Release);
            }
            tracing::info!("vr: stopped");
        })
        .map(|_| ())
        .map_err(|e| format!("could not start the VR thread: {e}"))
}

/// El runtime cargado a mano (se descarga al final, después de soltar todo lo de OpenXR).
struct Biblioteca(HMODULE);

impl Drop for Biblioteca {
    fn drop(&mut self) {
        // SAFETY: el módulo lo cargó `cargar_runtime` y ya no queda nada suyo en uso.
        unsafe {
            let _ = FreeLibrary(self.0);
        }
    }
}

/// Carga el runtime y negocia con él (como el loader): devuelve su `xrGetInstanceProcAddr`.
fn cargar_runtime(rt: &runtime::Runtime) -> Result<(Biblioteca, xr::sys::pfn::GetInstanceProcAddr), String> {
    // SAFETY: carga la biblioteca que nombra el manifiesto del runtime elegido en el sistema.
    let modulo = unsafe { LoadLibraryW(&HSTRING::from(rt.biblioteca.as_os_str())) }
        .map_err(|e| format!("could not load the OpenXR runtime: {e}"))?;
    let bib = Biblioteca(modulo);
    // SAFETY: símbolo de la interfaz loader↔runtime de OpenXR, con su firma de openxr-sys.
    let negociar: xr::sys::pfn::NegotiateLoaderRuntimeInterface = unsafe {
        let f = GetProcAddress(modulo, PCSTR(c"xrNegotiateLoaderRuntimeInterface".as_ptr().cast()))
            .ok_or("the OpenXR runtime has no xrNegotiateLoaderRuntimeInterface")?;
        std::mem::transmute::<unsafe extern "system" fn() -> isize, xr::sys::pfn::NegotiateLoaderRuntimeInterface>(f)
    };
    let info = xr::sys::NegotiateLoaderInfo {
        struct_type: xr::sys::NegotiateLoaderInfo::TYPE,
        struct_version: xr::sys::NegotiateLoaderInfo::VERSION,
        struct_size: std::mem::size_of::<xr::sys::NegotiateLoaderInfo>(),
        min_interface_version: 1,
        max_interface_version: 1,
        min_api_version: xr::Version::new(1, 0, 0),
        max_api_version: xr::Version::new(1, 0x3ff, 0xfff),
    };
    let mut pedido = xr::sys::NegotiateRuntimeRequest {
        struct_type: xr::sys::NegotiateRuntimeRequest::TYPE,
        struct_version: xr::sys::NegotiateRuntimeRequest::VERSION,
        struct_size: std::mem::size_of::<xr::sys::NegotiateRuntimeRequest>(),
        runtime_interface_version: 0,
        runtime_api_version: xr::Version::new(0, 0, 0),
        get_instance_proc_addr: None,
    };
    // SAFETY: estructuras completas con su tipo, versión y tamaño.
    let r = unsafe { negociar(&info, &mut pedido) };
    if r != xr::sys::Result::SUCCESS {
        return Err(format!("OpenXR runtime negotiation failed: {r:?}"));
    }
    let gipa = pedido
        .get_instance_proc_addr
        .ok_or("the OpenXR runtime gave no xrGetInstanceProcAddr")?;
    Ok((bib, gipa))
}

/// Un dispositivo D3D11 en la GPU `luid`.
fn dispositivo_en(luid: (u32, i32)) -> Result<(ID3D11Device, ID3D11DeviceContext), String> {
    // SAFETY: llamadas DXGI/D3D11 con parámetros válidos; las interfaces quedan en Option.
    unsafe {
        let fabrica: IDXGIFactory4 = CreateDXGIFactory1().map_err(|e| format!("DXGI: {e}"))?;
        let adaptador: IDXGIAdapter1 = fabrica
            .EnumAdapterByLuid(windows::Win32::Foundation::LUID { LowPart: luid.0, HighPart: luid.1 })
            .map_err(|e| format!("the headset GPU was not found: {e}"))?;
        let (mut device, mut context) = (None, None);
        D3D11CreateDevice(
            &adaptador,
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
        .map_err(|e| format!("could not create the D3D11 device for the headset: {e}"))?;
        Ok((device.ok_or("no D3D11 device")?, context.ok_or("no D3D11 context")?))
    }
}

/// Lo abierto de la textura del video en el dispositivo del visor.
struct Fuente {
    compartida: Compartida,
    tex: ID3D11Texture2D,
    km: IDXGIKeyedMutex,
}

fn abrir_fuente(device: &ID3D11Device, c: Compartida) -> Result<Fuente, String> {
    // SAFETY: handle compartido publicado por el hilo del video, en la misma GPU.
    unsafe {
        let mut tex: Option<ID3D11Texture2D> = None;
        device
            .OpenSharedResource(HANDLE(c.handle as *mut c_void), &mut tex)
            .map_err(|e| format!("could not open the shared frame texture: {e}"))?;
        let tex = tex.ok_or("could not open the shared frame texture")?;
        let km: IDXGIKeyedMutex = tex.cast().map_err(|e| format!("keyed mutex: {e}"))?;
        Ok(Fuente { compartida: c, tex, km })
    }
}

const VISTA: xr::ViewConfigurationType = xr::ViewConfigurationType::PRIMARY_STEREO;

/// Para `map_err`: el error de OpenXR con lo que se estaba haciendo.
fn err(que: &'static str) -> impl Fn(xr::sys::Result) -> String {
    move |e| format!("{que}: {e}")
}

fn sesion(rt: &runtime::Runtime, panel: Panel, vuelta: u64) -> Result<(), String> {
    let (_bib, gipa) = cargar_runtime(rt)?;
    // SAFETY: `gipa` viene de la negociación con el runtime, que sigue cargado (`_bib`).
    let entry = unsafe { xr::Entry::from_get_instance_proc_addr(gipa, &()) }.map_err(err("OpenXR entry"))?;
    let extensiones = entry.enumerate_extensions().map_err(err("OpenXR extensions"))?;
    if !extensiones.khr_d3d11_enable {
        return Err("the OpenXR runtime has no D3D11 support (XR_KHR_D3D11_enable)".into());
    }
    let mut pedidas = xr::ExtensionSet::default();
    pedidas.khr_d3d11_enable = true;
    let instancia = entry
        .create_instance(
            &xr::ApplicationInfo {
                application_name: "Axolot",
                application_version: 1,
                engine_name: "Axolot",
                engine_version: 1,
                api_version: xr::Version::new(1, 0, 0),
            },
            &pedidas,
            &[],
            &(),
        )
        .map_err(err("OpenXR instance"))?;

    // El visor puede estar apagado o sin poner: se reintenta mientras siga pedido.
    let sistema = loop {
        if !sigue(vuelta) {
            return Ok(());
        }
        match instancia.system(xr::FormFactor::HEAD_MOUNTED_DISPLAY) {
            Ok(s) => break s,
            Err(xr::sys::Result::ERROR_FORM_FACTOR_UNAVAILABLE) => {
                std::thread::sleep(Duration::from_secs(2));
            }
            Err(e) => return Err(format!("OpenXR system: {e}")),
        }
    };
    let req = <xr::D3D11 as xr::Graphics>::requirements(&instancia, sistema).map_err(err("D3D11 requirements"))?;
    let luid_visor = (req.adapter_luid.LowPart, req.adapter_luid.HighPart);

    // Hace falta el primer cuadro para saber en qué GPU está el video.
    let primera = loop {
        if !sigue(vuelta) {
            return Ok(());
        }
        if let Some(c) = compartida() {
            break c;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    if primera.luid != luid_visor {
        return Err("the headset is on a different GPU than the video (choose that GPU in Settings)".into());
    }
    let (device, context) = dispositivo_en(luid_visor)?;

    // SAFETY: dispositivo D3D11 propio en la GPU que pide el runtime.
    let (session, mut esperar, mut cuadros) = unsafe {
        instancia.create_session::<xr::D3D11>(
            sistema,
            &xr::d3d::SessionCreateInfoD3D11 { device: device.as_raw() as *mut _ },
        )
    }
    .map_err(err("OpenXR session"))?;
    let espacio = session
        .create_reference_space(xr::ReferenceSpaceType::LOCAL, xr::Posef::IDENTITY)
        .map_err(err("OpenXR space"))?;
    let mezcla = instancia
        .enumerate_environment_blend_modes(sistema, VISTA)
        .map_err(err("OpenXR blend modes"))?
        .first()
        .copied()
        .unwrap_or(xr::EnvironmentBlendMode::OPAQUE);
    let formatos = session.enumerate_swapchain_formats().map_err(err("OpenXR swapchain formats"))?;
    // El video ya viene en sRGB (BGRA8 de la ventana): con _SRGB el compositor no lo vuelve a
    // convertir. CopyResource vale entre BGRA8 y BGRA8_SRGB.
    let formato = [DXGI_FORMAT_B8G8R8A8_UNORM_SRGB, DXGI_FORMAT_B8G8R8A8_UNORM]
        .into_iter()
        .map(|f| f.0 as u32)
        .find(|f| formatos.contains(f))
        .ok_or("the OpenXR runtime has no BGRA8 swapchain format")?;

    let mut fuente: Option<Fuente> = None;
    let mut cadena: Option<(xr::Swapchain<xr::D3D11>, Vec<ID3D11Texture2D>, u32, u32)> = None;
    let mut hay_cuadro = false;
    let mut corriendo = false;
    let mut eventos = xr::EventDataBuffer::new();
    let pose = panel.pose([0.0, 0.0, 0.0], 0.0);
    let pose = xr::Posef {
        orientation: xr::Quaternionf {
            x: pose.orientacion[0],
            y: pose.orientacion[1],
            z: pose.orientacion[2],
            w: pose.orientacion[3],
        },
        position: xr::Vector3f { x: pose.posicion[0], y: pose.posicion[1], z: pose.posicion[2] },
    };

    loop {
        // Pedido de parar: se termina la sesión y se espera a que el runtime diga que salió.
        if !sigue(vuelta) && corriendo {
            let _ = session.request_exit();
        }
        while let Some(ev) = instancia.poll_event(&mut eventos).map_err(err("OpenXR events"))? {
            match ev {
                xr::Event::SessionStateChanged(e) => match e.state() {
                    xr::SessionState::READY => {
                        session.begin(VISTA).map_err(err("OpenXR begin"))?;
                        corriendo = true;
                        estado_de(vuelta, Estado::Mostrando);
                    }
                    xr::SessionState::STOPPING => {
                        session.end().map_err(err("OpenXR end"))?;
                        corriendo = false;
                        estado_de(vuelta, Estado::Esperando);
                    }
                    xr::SessionState::EXITING | xr::SessionState::LOSS_PENDING => return Ok(()),
                    _ => {}
                },
                xr::Event::InstanceLossPending(_) => return Ok(()),
                _ => {}
            }
        }
        if !corriendo {
            if !sigue(vuelta) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(50));
            continue;
        }

        let estado = esperar.wait().map_err(err("OpenXR wait frame"))?;
        cuadros.begin().map_err(err("OpenXR begin frame"))?;
        if !estado.should_render {
            cuadros
                .end(estado.predicted_display_time, mezcla, &[])
                .map_err(err("OpenXR end frame"))?;
            continue;
        }

        // ¿Textura nueva del video (otro tamaño)? Se abre y, si cambió el tamaño, se rehace la
        // cadena del visor.
        if let Some(c) = compartida() {
            if fuente.as_ref().is_none_or(|f| f.compartida.generacion != c.generacion) {
                fuente = Some(abrir_fuente(&device, c)?);
            }
        }
        if let Some(f) = &fuente {
            let (w, h) = (f.compartida.ancho, f.compartida.alto);
            if cadena.as_ref().is_none_or(|(_, _, cw, ch)| (*cw, *ch) != (w, h)) {
                // La cadena vieja se suelta antes de pedir otra.
                drop(cadena.take());
                hay_cuadro = false;
                let sc = session
                    .create_swapchain(&xr::SwapchainCreateInfo {
                        create_flags: xr::SwapchainCreateFlags::EMPTY,
                        usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT
                            | xr::SwapchainUsageFlags::TRANSFER_DST,
                        format: formato,
                        sample_count: 1,
                        width: w,
                        height: h,
                        face_count: 1,
                        array_size: 1,
                        mip_count: 1,
                    })
                    .map_err(err("OpenXR swapchain"))?;
                let imagenes = sc
                    .enumerate_images()
                    .map_err(err("OpenXR swapchain images"))?
                    .into_iter()
                    .filter_map(|p| {
                        // SAFETY: punteros de texturas D3D11 vivos mientras viva la cadena.
                        unsafe { ID3D11Texture2D::from_raw_borrowed(&p) }.cloned()
                    })
                    .collect();
                cadena = Some((sc, imagenes, w, h));
            }
            // Cuadro nuevo: del video directo a una imagen de la cadena. Si no hay, la capa
            // muestra la última imagen soltada (OpenXR la repite).
            if let Some((sc, imagenes, _, _)) = cadena.as_mut() {
                if tomar(&f.km, 1) {
                    let copia = (|| {
                        let i = sc.acquire_image().map_err(err("OpenXR acquire image"))? as usize;
                        sc.wait_image(xr::Duration::INFINITE).map_err(err("OpenXR wait image"))?;
                        if let Some(img) = imagenes.get(i) {
                            // SAFETY: mismo dispositivo y tamaño; BGRA8 → BGRA8(_SRGB) es una
                            // copia válida (mismo grupo de formatos).
                            unsafe { context.CopyResource(img, &f.tex) };
                        }
                        sc.release_image().map_err(err("OpenXR release image"))
                    })();
                    // SAFETY: se devuelve al hilo del video (clave 0) pase lo que pase.
                    unsafe {
                        let _ = f.km.ReleaseSync(0);
                    }
                    copia?;
                    hay_cuadro = true;
                }
            }
        }

        let capa;
        let mut capas: Vec<&xr::CompositionLayerBase<'_, xr::D3D11>> = Vec::new();
        if let (Some((sc, _, w, h)), true) = (cadena.as_ref(), hay_cuadro) {
            let (ancho_m, alto_m) = panel.tamano(*w, *h);
            capa = xr::CompositionLayerQuad::new()
                .space(&espacio)
                .eye_visibility(xr::EyeVisibility::BOTH)
                .sub_image(
                    xr::SwapchainSubImage::new()
                        .swapchain(sc)
                        .image_rect(xr::Rect2Di {
                            offset: xr::Offset2Di { x: 0, y: 0 },
                            extent: xr::Extent2Di { width: *w as i32, height: *h as i32 },
                        })
                        .image_array_index(0),
                )
                .pose(pose)
                .size(xr::Extent2Df { width: ancho_m, height: alto_m });
            capas.push(&capa);
        }
        cuadros
            .end(estado.predicted_display_time, mezcla, &capas)
            .map_err(err("OpenXR end frame"))?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_CPU_ACCESS_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_SUBRESOURCE_DATA,
        D3D11_USAGE_STAGING,
    };

    /// Un dispositivo D3D11 sin ventana (`None` si el equipo no tiene GPU con D3D11).
    fn dispositivo() -> Option<(ID3D11Device, ID3D11DeviceContext)> {
        let (mut d, mut c) = (None, None);
        // SAFETY: parámetros válidos; las interfaces quedan en Option.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut d),
                None,
                Some(&mut c),
            )
            .ok()?;
        }
        Some((d?, c?))
    }

    fn textura(d: &ID3D11Device, w: u32, h: u32, staging: bool, datos: Option<&[u32]>) -> ID3D11Texture2D {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: if staging { D3D11_USAGE_STAGING } else { D3D11_USAGE_DEFAULT },
            BindFlags: if staging { 0 } else { D3D11_BIND_SHADER_RESOURCE.0 as u32 },
            CPUAccessFlags: if staging { D3D11_CPU_ACCESS_READ.0 as u32 } else { 0 },
            MiscFlags: 0,
        };
        let inicial = datos.map(|p| D3D11_SUBRESOURCE_DATA {
            pSysMem: p.as_ptr().cast(),
            SysMemPitch: w * 4,
            SysMemSlicePitch: 0,
        });
        let mut t = None;
        // SAFETY: descripción válida; `datos` tiene w×h píxeles.
        unsafe { d.CreateTexture2D(&desc, inicial.as_ref().map(|i| i as *const _), Some(&mut t)) }.unwrap();
        t.unwrap()
    }

    /// Lo que hace el hilo del video (`entregar`) llega al dispositivo del visor por la textura
    /// compartida, en la GPU y solo la parte del video. Sin visor ni runtime: dos dispositivos.
    #[test]
    fn el_cuadro_pasa_al_dispositivo_del_visor() {
        let (Some((dv, cv)), Some((dx, cx))) = (dispositivo(), dispositivo()) else {
            eprintln!("sin GPU con D3D11: se salta");
            return;
        };
        // Ventana de 8×4: a la izquierda (x < 2) negro, el video (2..6) con el valor de su x.
        let (w, h) = (8u32, 4u32);
        let pix: Vec<u32> = (0..w * h).map(|i| if (2..6).contains(&(i % w)) { 0xff00_0000 | (i % w) } else { 0 }).collect();
        let ventana = textura(&dv, w, h, false, Some(&pix));
        let parte = crate::recorte((w, h), (2.0, 0.0, 4.0, 4.0)).unwrap();
        assert_eq!(parte, (2, 0, 4, 4));
        entregar(&dv, &cv, &ventana, parte);
        // SAFETY: vacía la cola del video para que la copia esté hecha antes de abrirla.
        unsafe { cv.Flush() };
        let c = compartida().expect("publicada");
        assert_eq!((c.ancho, c.alto), (4, 4));
        assert_eq!(c.luid, luid_de(&dv).unwrap());

        let f = abrir_fuente(&dx, c).unwrap();
        assert!(tomar(&f.km, 1), "el video la soltó con la clave 1");
        let lectura = textura(&dx, 4, 4, true, None);
        // SAFETY: mismo dispositivo, tamaño y formato; se lee de una textura «staging».
        let fila = unsafe {
            cx.CopyResource(&lectura, &f.tex);
            let _ = f.km.ReleaseSync(0);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            cx.Map(&lectura, 0, D3D11_MAP_READ, 0, Some(&mut m)).unwrap();
            let fila = std::slice::from_raw_parts(m.pData as *const u32, 4).to_vec();
            cx.Unmap(&lectura, 0);
            fila
        };
        assert_eq!(fila, [0xff00_0002, 0xff00_0003, 0xff00_0004, 0xff00_0005]);
        // Devuelta al video: el siguiente cuadro se puede volver a escribir.
        LOCAL.with(|l| assert!(tomar(&l.borrow().as_ref().unwrap().km, 0)));
        LOCAL.with(|l| unsafe {
            let _ = l.borrow().as_ref().unwrap().km.ReleaseSync(0);
        });
    }
}
