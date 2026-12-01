// SPDX-License-Identifier: AGPL-3.0-only
//! Win32/D3D11-FFI für den GPU-Video-Sink ([`super`]) — sämtliche `unsafe`-
//! Aufrufe des Moduls sind hier gekapselt (CONVENTIONS: FFI in `sys`-Modul).
//!
//! Bewusst schlank: Die windows-rs-COM-Wrapper besitzt der Render-Thread;
//! nach außen gehen nur rohe `*mut c_void`-Pointer (ID3D11Device*,
//! ID3D11DeviceContext*, ID3D11Texture2D*). Konsumenten:
//! * FFmpeg-D3D11VA (chiaki-media): teilt Device+Context (MT-protected) und
//!   dekodiert direkt auf diesem Device — CopySubresourceRegion läuft dann
//!   geräteintern ohne CPU-Roundtrip.
//! * CUDA-Interop (chiaki-media): registriert die BGRA-Textur
//!   (cuGraphicsD3D11RegisterResource) und schreibt VSR-Output hinein.

use std::os::raw::c_void;

use windows::core::{Interface, PCSTR, PCWSTR};
use windows::Win32::Foundation::{
    BOOL, COLORREF, HINSTANCE, HMODULE, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_UNKNOWN, // Extra: adaptador elegido
    D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
    D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, ID3DBlob, ID3DInclude,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11ClassLinkage, ID3D11DepthStencilView, ID3D11Device,
    ID3D11DeviceContext, ID3D11Multithread, ID3D11PixelShader, ID3D11RasterizerState,
    ID3D11RenderTargetView, ID3D11SamplerState, ID3D11ShaderResourceView, ID3D11Texture2D,
    ID3D11VertexShader, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BOX,
    D3D11_COMPARISON_ALWAYS, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CULL_NONE, D3D11_FILL_SOLID,
    D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_RASTERIZER_DESC, D3D11_SAMPLER_DESC,
    D3D11_SDK_VERSION, D3D11_SHADER_RESOURCE_VIEW_DESC, D3D11_SHADER_RESOURCE_VIEW_DESC_0,
    D3D11_TEXTURE2D_DESC, D3D11_TEXTURE_ADDRESS_CLAMP,
    D3D11_USAGE_DEFAULT, D3D11_VIEWPORT, ID3D11Buffer, D3D11_BIND_CONSTANT_BUFFER,
    D3D11_BUFFER_DESC, D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE3D_DESC, D3D11_USAGE_IMMUTABLE,
    ID3D11Texture3D,
};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12,
    DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R8G8_UNORM, DXGI_FORMAT_R8_UNORM,
    DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC, DXGI_FORMAT_R16G16B16A16_UNORM,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, IDXGIAdapter, IDXGIDevice1, IDXGIFactory2, IDXGIFactory5,
    DXGI_FEATURE_PRESENT_ALLOW_TEARING, DXGI_PRESENT_ALLOW_TEARING,
    DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING, IDXGIOutput, IDXGISwapChain1,
    DXGI_CREATE_FACTORY_FLAGS, DXGI_MWA_NO_ALT_ENTER, DXGI_PRESENT, DXGI_SCALING_NONE,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_EFFECT_FLIP_DISCARD,
    DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, FindWindowW, GetMessageW,
    GetClientRect, IsWindow, PostMessageW, PostQuitMessage, RegisterClassExW,
    SetLayeredWindowAttributes, SetTimer, SetWindowPos, ShowWindow, TranslateMessage, CS_HREDRAW,
    CS_VREDRAW, HMENU, HWND_BOTTOM, LWA_COLORKEY, MSG, SET_WINDOW_POS_FLAGS,
    SHOW_WINDOW_CMD, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE,
    WINDOW_STYLE, WM_APP, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};

/// Fehler-Typ der sys-Schicht (win32/d3d11 — HRESULTs bzw. Meldungen).
#[derive(Debug, thiserror::Error)]
pub enum SysError {
    #[error("win32/d3d11 call failed: {0}")]
    Windows(#[from] windows::core::Error),
    #[error("shader compile failed: {0}")]
    ShaderCompile(String),
    #[error("{0}")]
    Message(String),
}

pub type SysResult<T> = Result<T, SysError>;

// ---------------------------------------------------------------------------
// Fenster
// ---------------------------------------------------------------------------

/// `WM_APP`-Nachricht: ein neuer Videoframe liegt in der Mailbox.
pub const WM_APP_FRAME: u32 = WM_APP + 1;
/// `WM_APP`-Nachricht: Sink-Stop gewünscht (Owner-Drop).
pub const WM_APP_STOP: u32 = WM_APP + 2;

/// Fensterklasse des Video-Sinks (prozessweit einmalig registriert).
const CLASS_NAME: &str = "ChiakiGpuVideoSink";

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_APP_STOP {
        PostQuitMessage(0);
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// Registriert die Fensterklasse (idempotent — zweiter Aufruf ist ok).
pub fn register_class() -> SysResult<()> {
    unsafe {
        let hinstance = GetModuleHandleW(None)?;
        let name: windows::core::HSTRING = CLASS_NAME.into();
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            hInstance: HINSTANCE(hinstance.0),
            lpszClassName: PCWSTR(name.as_ptr()),
            ..Default::default()
        };
        if RegisterClassExW(&class) == 0 {
            let err = windows::core::Error::from_win32();
            const ERROR_CLASS_ALREADY_EXISTS: i32 = 1410; // 0x582 (Win32-Fehlercode)
            if err.code().0 & 0xFFFF != ERROR_CLASS_ALREADY_EXISTS {
                return Err(err.into());
            }
        }
        Ok(())
    }
}

/// Borderless, nicht aktivierbares Top-Level-Fenster (Video-Sink).
pub fn create_window(w: u32, h: u32) -> SysResult<HWND> {
    register_class()?;
    unsafe {
        let hinstance = GetModuleHandleW(None)?;
        let name: windows::core::HSTRING = CLASS_NAME.into();
        let hwnd = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            PCWSTR(name.as_ptr()),
            windows::core::w!("chiaki-gpu-video"),
            WINDOW_STYLE(WS_POPUP.0),
            0,
            0,
            w as i32,
            h as i32,
            HWND::default(),
            HMENU::default(),
            HINSTANCE(hinstance.0),
            None,
        )?;
        let _ = ShowWindow(hwnd, SHOW_WINDOW_CMD(SW_SHOWNOACTIVATE.0));
        Ok(hwnd)
    }
}

/// HWND eines Fensters anhand des exakten Titels (das gpui-Overlay-Fenster).
pub fn find_window_by_title(title: &str) -> Option<HWND> {
    let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe { FindWindowW(PCWSTR::null(), PCWSTR(wide.as_ptr())).ok() }
}

/// Lebt das Fensterhandle noch? (`IsWindow`) — Guard für alle Follow-Tick-
/// Fensteraufrufe gegen Teardown-Races: Overlay- und Sink-Fenster können
/// zwischen `FindWindowW` und dem eigentlichen Aufruf verschwinden; auf
/// toten HWNDs liefern SetWindowPos/ShowWindow/GetClientRect sonst
/// ERROR_INVALID_WINDOW_HANDLE (0x80070578) bzw. harte Fehler.
pub fn valid(hwnd: HWND) -> bool {
    unsafe { IsWindow(hwnd).as_bool() }
}

/// Client-Bereich eines Fensters in Bildschirmkoordinaten (physische Pixel).
/// `None`, wenn das Handle schon tot ist (Teardown-Race).
pub fn client_rect_screen(hwnd: HWND) -> Option<(i32, i32, u32, u32)> {
    if !valid(hwnd) {
        return None;
    }
    unsafe {
        let mut rc = RECT::default();
        GetClientRect(hwnd, &mut rc).ok()?;
        let mut origin = windows::Win32::Foundation::POINT { x: 0, y: 0 };
        let _ = ClientToScreen(hwnd, &mut origin);
        Some((
            origin.x,
            origin.y,
            (rc.right - rc.left).max(0) as u32,
            (rc.bottom - rc.top).max(0) as u32,
        ))
    }
}

/// Positioniert `hwnd` an (x, y, w, h) und direkt UNTERHALB von `anchor`
/// (gpui-Overlay-Fenster) in der Z-Ordnung (hAnchor precedes in Z-Order).
/// No-Op, wenn eins der beiden Handles schon tot ist (Teardown-Race).
///
/// # Safety
/// `hwnd`/`anchor` müssen Fensterhandles sein (werden auf Gültigkeit geprüft).
pub unsafe fn set_pos_below(hwnd: HWND, anchor: HWND, x: i32, y: i32, w: u32, h: u32) {
    if !valid(hwnd) || !valid(anchor) {
        return;
    }
    let _ = SetWindowPos(hwnd, anchor, x, y, w as i32, h as i32, SWP_NOACTIVATE);
}

/// Versteckt das Fenster (Overlay-Fenster verschwunden). No-Op auf totem
/// Handle (Teardown-Race).
///
/// # Safety
/// `hwnd` muss zum Sink-Fenster gehören (wird auf Gültigkeit geprüft).
pub unsafe fn hide_window(hwnd: HWND) {
    if !valid(hwnd) {
        return;
    }
    let flags: SET_WINDOW_POS_FLAGS = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    let _ = SetWindowPos(hwnd, HWND_BOTTOM, 0, 0, 0, 0, flags);
    let _ = ShowWindow(hwnd, SHOW_WINDOW_CMD(SW_HIDE.0));
}

/// Zeigt das Fenster wieder (ohne Fokus zu klauen). No-Op auf totem Handle
/// (Teardown-Race).
///
/// # Safety
/// `hwnd` muss zum Sink-Fenster gehören (wird auf Gültigkeit geprüft).
pub unsafe fn show_window_no_activate(hwnd: HWND) {
    if !valid(hwnd) {
        return;
    }
    let _ = ShowWindow(hwnd, SHOW_WINDOW_CMD(SW_SHOWNOACTIVATE.0));
}

/// Nächste Nachricht abholen (blockierend im Render-Thread). `false` = WM_QUIT.
pub fn get_message(msg: &mut MSG) -> bool {
    unsafe { GetMessageW(msg, HWND::default(), 0, 0).as_bool() }
}

pub fn translate_and_dispatch(msg: &MSG) {
    unsafe {
        let _ = TranslateMessage(msg);
        DispatchMessageW(msg);
    }
}

/// Frame-Wake-Nachricht posten (thread-safe; weckt den Message-Loop sofort).
///
/// # Safety
/// `hwnd` muss zum lebenden Sink-Fenster gehören.
pub unsafe fn post_frame(hwnd: HWND) {
    let _ = PostMessageW(hwnd, WM_APP_FRAME, WPARAM(0), LPARAM(0));
}

/// Stop-Nachricht posten (Owner-Drop → Render-Thread beendet sich).
///
/// # Safety
/// `hwnd` muss zum lebenden Sink-Fenster gehören.
pub unsafe fn post_stop(hwnd: HWND) {
    let _ = PostMessageW(hwnd, WM_APP_STOP, WPARAM(0), LPARAM(0));
}

/// Follow-Tick-Timer (WM_TIMER weckt den Message-Loop ohne Frames).
///
/// # Safety
/// `hwnd` muss zum lebenden Sink-Fenster gehören.
pub unsafe fn set_timer(hwnd: HWND, id: usize, ms: u32) {
    SetTimer(hwnd, id, ms, None);
}

/// LWA_COLORKEY auf ein Fenster legen — dokumentierter FALLBACK, falls die
/// gpui-DComp-Transparenz auf einer Maschine nicht greift (siehe Modul-Doku).
/// `rgb` = COLORREF (0x00BBGGRR). Benötigt WS_EX_LAYERED auf dem Fenster.
///
/// # Safety
/// `hwnd` muss gültig sein.
pub unsafe fn set_color_key(hwnd: HWND, rgb: u32) -> bool {
    SetLayeredWindowAttributes(hwnd, COLORREF(rgb), 0, LWA_COLORKEY).is_ok()
}

// ---------------------------------------------------------------------------
// D3D11
// ---------------------------------------------------------------------------

/// Besitzende D3D11-Objekte des Render-Threads.
pub struct D3d11 {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    pub swap_chain: IDXGISwapChain1,
    pub render_target: Option<ID3D11RenderTargetView>,
    pub rasterizer: ID3D11RasterizerState,
    pub width: u32,
    pub height: u32,
    /// Extra: la swapchain admite presentar sin esperar al refresco (tearing).
    pub tearing: bool,
    /// Extra: la swapchain está en HDR10 (`R10G10B10A2`, PQ/BT.2020) para RTX Video HDR.
    pub hdr10: bool,
}

/// Extra: pasa la swapchain a HDR10 (`R10G10B10A2` + `DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020`)
/// o la devuelve a SDR (BGRA8, sRGB). Solo si el monitor de la ventana admite ese espacio de
/// color; si no, error y queda como estaba. Después hay que volver a dibujar.
pub fn set_hdr10(d3d: &mut D3d11, si: bool) -> SysResult<()> {
    use windows::Win32::Graphics::Dxgi::Common::{
        DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
        DXGI_FORMAT_R10G10B10A2_UNORM,
    };
    use windows::Win32::Graphics::Dxgi::{IDXGISwapChain3, DXGI_SWAP_CHAIN_COLOR_SPACE_SUPPORT_FLAG_PRESENT};
    if d3d.hdr10 == si {
        return Ok(());
    }
    unsafe {
        let sc3: IDXGISwapChain3 = d3d.swap_chain.cast()?;
        let espacio = if si {
            DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020
        } else {
            DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709
        };
        let admite = sc3.CheckColorSpaceSupport(espacio).unwrap_or(0);
        if admite & DXGI_SWAP_CHAIN_COLOR_SPACE_SUPPORT_FLAG_PRESENT.0 as u32 == 0 {
            return Err(SysError::Message(format!("the output does not support color space {}", espacio.0)));
        }
        d3d.render_target = None;
        d3d.context.OMSetRenderTargets(None, None::<&ID3D11DepthStencilView>);
        let formato = if si { DXGI_FORMAT_R10G10B10A2_UNORM } else { DXGI_FORMAT_B8G8R8A8_UNORM };
        d3d.swap_chain.ResizeBuffers(
            0,
            d3d.width,
            d3d.height,
            formato,
            DXGI_SWAP_CHAIN_FLAG(flags_swapchain(d3d.tearing) as i32),
        )?;
        sc3.SetColorSpace1(espacio)?;
        d3d.render_target = create_backbuffer_view(&d3d.device, &d3d.swap_chain)?;
        d3d.hdr10 = si;
    }
    tracing::info!("GPU-Sink: swapchain in {}", if si { "HDR10" } else { "SDR" });
    Ok(())
}

/// Extra: presentar sin esperar al refresco cuando vsync está apagado (menos latencia en
/// pantalla completa; con VRR/FreeSync no se ve el corte). La pone la UI.
static TEARING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_tearing(si: bool) {
    TEARING.store(si, std::sync::atomic::Ordering::Relaxed);
}

/// ¿Admite el sistema presentar con tearing? (Windows 10 1709+ con driver WDDM 2.3+).
fn tearing_admitido(factory: &IDXGIFactory2) -> bool {
    let Ok(f5) = factory.cast::<IDXGIFactory5>() else {
        return false;
    };
    let mut si = BOOL(0);
    // SAFETY: consulta documentada con un BOOL de salida del tamaño indicado.
    unsafe {
        f5.CheckFeatureSupport(
            DXGI_FEATURE_PRESENT_ALLOW_TEARING,
            &mut si as *mut BOOL as *mut c_void,
            std::mem::size_of::<BOOL>() as u32,
        )
        .is_ok()
            && si.as_bool()
    }
}

fn flags_swapchain(tearing: bool) -> u32 {
    if tearing {
        DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING.0 as u32
    } else {
        0
    }
}

/// Device + FLIP_DISCARD-Swapchain für das Sink-Fenster (BGRA8; Present mit
/// SyncInterval 0 — wie der C++-Client „vsync aus" und wie gpui presentet).
pub fn create_device_and_swapchain(hwnd: HWND, width: u32, height: u32) -> SysResult<D3d11> {
    unsafe {
        // Extra: la GPU de alto rendimiento a propósito (PC con gráficos integrados y dedicada:
        // decodificar, dibujar y RTX Video/AMF en la misma). Sin GPU de verdad, la
        // predeterminada como antes. La swapchain se crea con la fábrica de ese adaptador.
        let elegido = chiaki_nvidia::adaptador::adaptador_preferido();
        let adaptador = elegido.as_ref().map(|(raw, _)| IDXGIAdapter::from_raw(*raw));
        if let Some((_, info)) = &elegido {
            tracing::info!("GPU-Sink: GPU {} (driver {})", info.nombre, info.driver());
        }
        let factory: IDXGIFactory2 = match &adaptador {
            Some(a) => a.GetParent()?,
            None => CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?,
        };
        let mut device: Option<ID3D11Device> = None;
        let mut context: Option<ID3D11DeviceContext> = None;
        let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
        let mut feature_level = D3D_FEATURE_LEVEL(0);
        D3D11CreateDevice(
            adaptador.as_ref(),
            if adaptador.is_some() { D3D_DRIVER_TYPE_UNKNOWN } else { D3D_DRIVER_TYPE_HARDWARE },
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut device),
            Some(&mut feature_level),
            Some(&mut context),
        )?;
        let device: ID3D11Device =
            device.ok_or_else(|| SysError::Message("D3D11CreateDevice: no device".into()))?;
        let context: ID3D11DeviceContext = context
            .ok_or_else(|| SysError::Message("D3D11CreateDevice: no context".into()))?;

        // Threadsicherheit: FFmpeg (Media-Thread) nutzt denselben Immediate-
        // Context für D3D11VA-Decode — MT-Protect serialisiert die Aufrufe.
        let mt: ID3D11Multithread = context.cast()?;
        let _ = mt.SetMultithreadProtected(BOOL(1));

        // Extra (latencia): como mucho 1 frame en cola de la GPU (el valor por defecto es 3).
        if let Ok(dxgi) = device.cast::<IDXGIDevice1>() {
            let _ = dxgi.SetMaximumFrameLatency(1);
        }

        let tearing = tearing_admitido(&factory);
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width,
            Height: height,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: false.into(),
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_NONE,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            Flags: flags_swapchain(tearing),
        };
        let swap_chain = factory.CreateSwapChainForHwnd(
            &device,
            hwnd,
            &desc,
            None,
            None::<&IDXGIOutput>,
        )?;
        let _ = factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER);

        let rasterizer_desc = D3D11_RASTERIZER_DESC {
            FillMode: D3D11_FILL_SOLID,
            CullMode: D3D11_CULL_NONE,
            ScissorEnable: BOOL(1),
            ..Default::default()
        };
        let mut rasterizer: Option<ID3D11RasterizerState> = None;
        device.CreateRasterizerState(&rasterizer_desc, Some(&mut rasterizer))?;
        let rasterizer = rasterizer
            .ok_or_else(|| SysError::Message("CreateRasterizerState: null".into()))?;

        let render_target = create_backbuffer_view(&device, &swap_chain)?;
        Ok(D3d11 {
            device,
            context,
            swap_chain,
            render_target,
            rasterizer,
            width,
            height,
            tearing,
            hdr10: false, // Extra
        })
    }
}

fn create_backbuffer_view(
    device: &ID3D11Device,
    swap_chain: &IDXGISwapChain1,
) -> SysResult<Option<ID3D11RenderTargetView>> {
    unsafe {
        let back: ID3D11Texture2D = swap_chain.GetBuffer(0)?;
        let mut rtv: Option<ID3D11RenderTargetView> = None;
        device.CreateRenderTargetView(&back, None, Some(&mut rtv))?;
        Ok(rtv)
    }
}

/// Swapchain nach Fenstergrößenänderung neu dimensionieren (+RTV neu bauen).
/// Muss vom Render-Thread laufen (besitzt die Objekte).
pub fn resize_swap_chain(d3d: &mut D3d11, width: u32, height: u32) -> SysResult<()> {
    if width == 0 || height == 0 {
        return Ok(());
    }
    unsafe {
        // Alle Backbuffer-Referenzen lösen (ResizeBuffers-Regel), dann resizen.
        d3d.render_target = None;
        d3d.context.OMSetRenderTargets(None, None::<&ID3D11DepthStencilView>);
        d3d.swap_chain.ResizeBuffers(
            0,
            width,
            height,
            DXGI_FORMAT_UNKNOWN,
            DXGI_SWAP_CHAIN_FLAG(flags_swapchain(d3d.tearing) as i32),
        )?;
        d3d.render_target = create_backbuffer_view(&d3d.device, &d3d.swap_chain)?;
        d3d.width = width;
        d3d.height = height;
    }
    Ok(())
}

/// NV12-Shader-Input-Textur (Y-Plane = Subresource 0, UV-Plane = Subresource 1).
pub struct Nv12Texture {
    pub texture: ID3D11Texture2D,
    pub srv_y: ID3D11ShaderResourceView,
    pub srv_uv: ID3D11ShaderResourceView,
}

pub fn create_nv12_texture(device: &ID3D11Device, width: u32, height: u32) -> SysResult<Nv12Texture> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_NV12,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let texture = unsafe {
        let mut tex: Option<ID3D11Texture2D> = None;
        device.CreateTexture2D(&desc, None, Some(&mut tex))?;
        tex.ok_or_else(|| SysError::Message("CreateTexture2D(NV12): null".into()))?
    };
    // Planare Formate: Plane-SRVs über TEXTURE2D-Views — das Format wählt die
    // Plane (D3D11.1 „plane SRVs"): R8_UNORM → Y-Plane, R8G8_UNORM → UV-Plane.
    // (Die TEXTURE2DARRAY-Variante mit FirstArraySlice = Plane wurde von der
    // RTX-4090-Treiberkette mit E_INVALIDARG abgelehnt — probe_d3d-Diagnose.)
    let srv_for = |fmt: DXGI_FORMAT| -> SysResult<ID3D11ShaderResourceView> {
        let srv_desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
            Format: fmt,
            ViewDimension: windows::Win32::Graphics::Direct3D::D3D_SRV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: windows::Win32::Graphics::Direct3D11::D3D11_TEX2D_SRV {
                    MostDetailedMip: 0,
                    MipLevels: 1,
                },
            },
        };
        let mut srv: Option<ID3D11ShaderResourceView> = None;
        unsafe { device.CreateShaderResourceView(&texture, Some(&srv_desc), Some(&mut srv))? };
        Ok(srv.ok_or_else(|| SysError::Message("CreateShaderResourceView(NV12): null".into()))?)
    };
    let srv_y = srv_for(DXGI_FORMAT_R8_UNORM)?;
    let srv_uv = srv_for(DXGI_FORMAT_R8G8_UNORM)?;
    Ok(Nv12Texture { texture, srv_y, srv_uv })
}

/// Extra: textura P010 (HEVC Main10, el HDR de la PS5) con las vistas de luma (R16) y croma
/// (R16G16), como la NV12 pero de 10 bits (arriba de cada palabra de 16).
pub fn create_p010_texture(device: &ID3D11Device, width: u32, height: u32) -> SysResult<Nv12Texture> {
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_P010, DXGI_FORMAT_R16G16_UNORM, DXGI_FORMAT_R16_UNORM};
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_P010,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let texture = unsafe {
        let mut tex: Option<ID3D11Texture2D> = None;
        device.CreateTexture2D(&desc, None, Some(&mut tex))?;
        tex.ok_or_else(|| SysError::Message("CreateTexture2D(P010): null".into()))?
    };
    let srv_for = |fmt: DXGI_FORMAT| -> SysResult<ID3D11ShaderResourceView> {
        let srv_desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
            Format: fmt,
            ViewDimension: windows::Win32::Graphics::Direct3D::D3D_SRV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: windows::Win32::Graphics::Direct3D11::D3D11_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1 },
            },
        };
        let mut srv: Option<ID3D11ShaderResourceView> = None;
        unsafe { device.CreateShaderResourceView(&texture, Some(&srv_desc), Some(&mut srv))? };
        srv.ok_or_else(|| SysError::Message("CreateShaderResourceView(P010): null".into()))
    };
    let srv_y = srv_for(DXGI_FORMAT_R16_UNORM)?;
    let srv_uv = srv_for(DXGI_FORMAT_R16G16_UNORM)?;
    Ok(Nv12Texture { texture, srv_y, srv_uv })
}

/// RGBA8-Shader-Input-Textur (DXGI_FORMAT_R8G8B8A8_UNORM) — Ziel des CUDA-
/// Interops: der VSR-Output ist NVCV_RGBA (R,G,B,A-Bytes) und der SDK-Transfer
/// verlangt formatgleiche Images (RGBA→BGRA-Swizzle wird nicht bedient,
/// NVCV_ERR_PIXELFORMAT) — deshalb R8G8B8A8 und KEIN Swizzle im Shader.
pub struct RgbaTexture {
    pub texture: ID3D11Texture2D,
    pub srv: ID3D11ShaderResourceView,
}

pub fn create_rgba_texture(device: &ID3D11Device, width: u32, height: u32) -> SysResult<RgbaTexture> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        // BIND_RENDER_TARGET: erlaubt auch ClearRenderTargetView auf die
        // Interop-Textur (z. B. bei Source-Wechsel auf leer).
        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let texture = unsafe {
        let mut tex: Option<ID3D11Texture2D> = None;
        device.CreateTexture2D(&desc, None, Some(&mut tex))?;
        tex.ok_or_else(|| SysError::Message("CreateTexture2D(RGBA): null".into()))?
    };
    let mut srv: Option<ID3D11ShaderResourceView> = None;
    unsafe { device.CreateShaderResourceView(&texture, None, Some(&mut srv))? };
    let srv = srv.ok_or_else(|| SysError::Message("CreateShaderResourceView(RGBA): null".into()))?;
    Ok(RgbaTexture { texture, srv })
}

/// Ein NV12-Frame in die NV12-Textur hochladen (UpdateSubresource, zwei Planes).
///
/// # Safety
/// `tex` muss vom `context`-Device stammen; die Slices müssen mindestens
/// stride*rows Bytes liefern (wird geprüft).
pub unsafe fn update_nv12(
    context: &ID3D11DeviceContext,
    tex: &ID3D11Texture2D,
    y: &[u8],
    y_stride: usize,
    uv: &[u8],
    uv_stride: usize,
    width: u32,
    height: u32,
) -> SysResult<()> {
    let y_rows = height as usize;
    let uv_rows = height as usize / 2;
    if y.len() < y_stride * y_rows || uv.len() < uv_stride * uv_rows {
        return Err(SysError::Message(format!(
            "NV12 plane too small: y {} < {}, uv {} < {}",
            y.len(),
            y_stride * y_rows,
            uv.len(),
            uv_stride * uv_rows
        )));
    }
    // Extra (arreglo): en D3D11 una textura NV12 es UN subrecurso con Y y UV; UpdateSubresource
    // del subrecurso 0 lee las filas de Y y, a continuación, las de UV con el mismo paso. El
    // «subrecurso 1» de antes no existe: en una RTX 5070 Ti no escribía el croma (imagen sin
    // color) y leía de más del búfer (acceso inválido con un búfer justo).
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    tex.GetDesc(&mut desc);
    if (desc.Width, desc.Height) != (width, height) {
        return Err(SysError::Message(format!(
            "NV12 texture is {}x{}, frame is {width}x{height}",
            desc.Width, desc.Height
        )));
    }
    let pegados = y_stride == uv_stride
        && std::ptr::eq(uv.as_ptr(), y.as_ptr().wrapping_add(y_stride * y_rows));
    let junto: Vec<u8>;
    let (datos, paso) = if pegados {
        (y.as_ptr(), y_stride)
    } else {
        let paso = width as usize;
        let mut v = Vec::with_capacity(paso * (y_rows + uv_rows));
        for r in 0..y_rows {
            v.extend_from_slice(&y[r * y_stride..r * y_stride + paso]);
        }
        for r in 0..uv_rows {
            v.extend_from_slice(&uv[r * uv_stride..r * uv_stride + paso]);
        }
        junto = v;
        (junto.as_ptr(), paso)
    };
    context.UpdateSubresource(tex, 0, None, datos.cast(), paso as u32, 0);
    Ok(())
}

/// GPU-GPU-Kopie aus einer FFmpeg-D3D11VA-Textur-ARRAY-Quelle in unsere
/// NV12-Textur (kein CPU-Roundtrip). `array_index` = Textur-Array-Index des
/// Frames (FFmpeg: `frame->data[1] as isize`).
///
/// # Safety
/// `src`/`dst` müssen Texturen DESSELBEN Devices sein (Decoder teilt den
/// Sink-Device) und der Aufrufer muss den Context serialisiert nutzen
/// (Render-Thread oder MT-protected).
pub unsafe fn copy_d3d11_nv12(
    context: &ID3D11DeviceContext,
    src: &ID3D11Texture2D,
    array_index: u32,
    dst: &ID3D11Texture2D,
) {
    // Extra (arreglo): en D3D11 el subrecurso `array_index` de un arreglo NV12 es el corte
    // ENTERO (luma y croma); no hay un subrecurso por plano. La fórmula anterior
    // (`array_index * 2` y `* 2 + 1`) copiaba otro corte, o nada cuando se salía del arreglo:
    // con FFmpeg en una RTX 5070 Ti (cortes 16-19 de 20) el sink quedaba en negro. Ver
    // `tests/d3d11va_copia.rs`. Se copia lo que cabe en el destino (mide lo mismo que la
    // superficie del decodificador, que FFmpeg alinea: p. ej. 1080 → 1088 filas).
    let (mut d, mut s) = (D3D11_TEXTURE2D_DESC::default(), D3D11_TEXTURE2D_DESC::default());
    dst.GetDesc(&mut d);
    src.GetDesc(&mut s);
    let caja = D3D11_BOX {
        left: 0,
        top: 0,
        front: 0,
        right: d.Width.min(s.Width) & !1,
        bottom: d.Height.min(s.Height) & !1,
        back: 1,
    };
    context.CopySubresourceRegion(dst, 0, 0, 0, 0, src, array_index, Some(&caja));
}

// ---------------------------------------------------------------------------
// Shader (HLSL → D3DCompile; d3dcompiler_47 ist Bestandteil von Windows)
// ---------------------------------------------------------------------------

const VS_SRC: &str = r#"
struct VSOut {
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};

VSOut main(uint vid : SV_VertexID) {
    VSOut o;
    float2 uv = float2((vid << 1) & 2, vid & 2);
    o.uv = uv;
    o.pos = float4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    return o;
}
"#;

/// Extra: conversión YUV → RGB común a los sombreadores NV12, con la matriz y el rango
/// que señala el stream (`chiaki_media::colorimetria`), viveza opcional y tramado (ruido
/// de ±½ nivel que evita las bandas al cuantizar a 8 bits, como hace mpv).
const COLOR_HLSL: &str = r#"
cbuffer Color : register(b1) {
    float4 rango;  // yoff, yescala, cescala, coff
    float4 mat;    // cr_v, cg_u, cg_v, cb_u
    float4 extra;  // viveza, tramado, kr, kb
    float4 ajuste; // Extra: brillo, contraste, gamma, -
    float4 grado;  // Extra: saturación, temperatura, tamaño de la LUT (0 = sin), fuerza de la LUT
    float4 suave;  // Extra: FXAA (1 = sí), -, -, -
};

// Extra: LUT 3D (.cube) de Ajustes.
Texture3D    lutTex  : register(t2);
SamplerState lutSamp : register(s1);

// Extra: temperatura (−1 fría … 1 cálida, como un balance de blancos que conserva la luma),
// saturación (1 = igual) y la LUT, después del brillo, el contraste y la gamma.
float3 gradear(float3 rgb) {
    const float3 k709 = float3(0.2126, 0.7152, 0.0722);
    if (abs(grado.y) > 0.001) {
        float l0 = dot(rgb, k709);
        rgb *= float3(1.0 + 0.12 * grado.y, 1.0, 1.0 - 0.12 * grado.y);
        rgb = saturate(rgb * (l0 / max(dot(rgb, k709), 1e-4)));
    }
    if (abs(grado.x - 1.0) > 0.001) {
        float l = dot(rgb, k709);
        rgb = saturate(lerp(l.xxx, rgb, grado.x));
    }
    if (grado.z > 1.5) {
        // Centro de los texeles de las puntas: 0 y 1 caen justo en el primer y el último punto.
        float3 p = saturate(rgb) * ((grado.z - 1.0) / grado.z) + 0.5 / grado.z;
        rgb = lerp(rgb, lutTex.SampleLevel(lutSamp, p, 0).rgb, grado.w);
    }
    return rgb;
}

float3 a_rgb(float y, float2 c, float2 pos) {
    float yy = (y - rango.x) * rango.y;
    float2 uv = (c - rango.w) * rango.z;
    float3 rgb = saturate(float3(yy + mat.x * uv.y,
                                 yy - mat.y * uv.x - mat.z * uv.y,
                                 yy + mat.w * uv.x));
    if (extra.x > 0.0) {
        // Viveza: satura más lo que está apagado y casi nada lo que ya es intenso.
        float l = dot(rgb, float3(extra.z, 1.0 - extra.z - extra.w, extra.w));
        float s = max(rgb.r, max(rgb.g, rgb.b)) - min(rgb.r, min(rgb.g, rgb.b));
        rgb = saturate(lerp(l.xxx, rgb, 1.0 + extra.x * (1.0 - s)));
    }
    // Extra: brillo y contraste alrededor del gris medio, y gamma (1 = sin cambio).
    rgb = saturate((rgb - 0.5) * ajuste.y + 0.5 + ajuste.x);
    if (abs(ajuste.z - 1.0) > 0.001 && ajuste.z > 0.0) {
        rgb = pow(rgb, 1.0 / ajuste.z);
    }
    rgb = gradear(rgb);
    if (extra.y > 0.0) {
        float n = frac(52.9829189 * frac(dot(pos, float2(0.06711056, 0.00583715))));
        rgb += (n - 0.5) / 255.0;
    }
    return rgb;
}

// Croma 4:2:0 de H.264/HEVC («left», el de por defecto): cada muestra va alineada con una
// columna par de la luma, medio píxel de luma a la izquierda de donde la supone el muestreo
// bilineal (centrada). Sin esto los bordes de color quedan corridos medio píxel.
float2 croma_uv(Texture2D luma, float2 uv) {
    uint w, h;
    luma.GetDimensions(w, h);
    return uv + float2(0.5 / float(w), 0.0);
}

// Extra: FXAA (el suavizado de bordes de Timothy Lottes, en su variante rápida): donde hay un
// borde con contraste, se mezcla a lo largo del borde. Directo sobre el NV12: decide la luma y el
// color sale de las mismas posiciones (pasar a RGB es lineal: mezclar antes o después da lo
// mismo). Sin borde devuelve false y deja `y` y `c` como estaban.
bool fxaa_nv12(Texture2D yt, Texture2D ct, SamplerState s, float2 p, inout float y,
               inout float2 c) {
    uint w, h;
    yt.GetDimensions(w, h);
    float2 tx = 1.0 / float2(w, h);
    float m = yt.SampleLevel(s, p, 0).r;
    float nw = yt.SampleLevel(s, p + float2(-0.5, -0.5) * tx, 0).r;
    float ne = yt.SampleLevel(s, p + float2(0.5, -0.5) * tx, 0).r;
    float sw = yt.SampleLevel(s, p + float2(-0.5, 0.5) * tx, 0).r;
    float se = yt.SampleLevel(s, p + float2(0.5, 0.5) * tx, 0).r;
    float mn = min(m, min(min(nw, ne), min(sw, se)));
    float mx = max(m, max(max(nw, ne), max(sw, se)));
    if (mx - mn < max(0.05, mx * 0.125)) {
        return false;
    }
    float2 d = float2((sw + se) - (nw + ne), (nw + sw) - (ne + se));
    float reduce = max((nw + ne + sw + se) * (0.25 / 8.0), 1.0 / 128.0);
    d = clamp(d / (min(abs(d.x), abs(d.y)) + reduce), -8.0, 8.0) * tx;
    float2 a0 = p + d * (1.0 / 3.0 - 0.5);
    float2 a1 = p + d * (2.0 / 3.0 - 0.5);
    float2 b0 = p - d * 0.5;
    float2 b1 = p + d * 0.5;
    float ya = 0.5 * (yt.SampleLevel(s, a0, 0).r + yt.SampleLevel(s, a1, 0).r);
    float2 ca = 0.5 * (ct.SampleLevel(s, croma_uv(yt, a0), 0).rg
                       + ct.SampleLevel(s, croma_uv(yt, a1), 0).rg);
    float yb = 0.5 * ya + 0.25 * (yt.SampleLevel(s, b0, 0).r + yt.SampleLevel(s, b1, 0).r);
    float2 cb = 0.5 * ca + 0.25 * (ct.SampleLevel(s, croma_uv(yt, b0), 0).rg
                                   + ct.SampleLevel(s, croma_uv(yt, b1), 0).rg);
    // Si la mezcla ancha se sale del rango de los vecinos, cruzó otro borde: la angosta.
    bool ancha = yb >= mn && yb <= mx;
    y = ancha ? yb : ya;
    c = ancha ? cb : ca;
    return true;
}
"#;

/// NV12 → BGRA (Matriz y rango según el stream: ver [`COLOR_HLSL`]).
const PS_NV12_SRC: &str = r#"
Texture2D    yTex    : register(t0);
Texture2D    uvTex   : register(t1);
SamplerState linSamp : register(s0);

struct VSOut {
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};

float4 main(VSOut i) : SV_Target {
    float y = yTex.Sample(linSamp, i.uv).r;
    float2 uv = uvTex.Sample(linSamp, croma_uv(yTex, i.uv)).rg;
    if (suave.x > 0.5) {
        fxaa_nv12(yTex, uvTex, linSamp, i.uv, y, uv);
    }
    return float4(a_rgb(y, uv, i.pos.xy), 1.0);
}
"#;

/// Extra «nitidez»: NV12 → BGRA como `PS_NV12_SRC`, pero la luma se escala con
/// Catmull-Rom (9 lecturas) y se afila con AMD FidelityFX CAS (contraste adaptativo, la
/// base del RCAS de FSR 1). El croma sigue bilineal: el ojo apenas lo nota y no colorea
/// los bordes.
///
/// Basado en ffx_cas.h — Copyright (c) 2020 Advanced Micro Devices, Inc. Licencia MIT:
/// Permission is hereby granted, free of charge, to any person obtaining a copy of this
/// software and associated documentation files (the 'Software'), to deal in the Software
/// without restriction, including without limitation the rights to use, copy, modify, merge,
/// publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons
/// to whom the Software is furnished to do so, subject to the following conditions: The above
/// copyright notice and this permission notice shall be included in all copies or substantial
/// portions of the Software. THE SOFTWARE IS PROVIDED 'AS IS', WITHOUT WARRANTY OF ANY KIND,
/// EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS
/// FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT
/// HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF
/// CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE
/// USE OR OTHER DEALINGS IN THE SOFTWARE.
const PS_NV12_CAS_SRC: &str = r#"
Texture2D    yTex    : register(t0);
Texture2D    uvTex   : register(t1);
SamplerState linSamp : register(s0);

cbuffer Nitidez : register(b0) {
    float2 texel;   // 1 / tamaño del video
    float  fuerza;  // 0..1
    float  _pad;
};

struct VSOut {
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};

float Y(float2 p) { return yTex.SampleLevel(linSamp, p, 0).r; }

// Catmull-Rom con 9 lecturas bilineales (técnica clásica de MJP).
float catmull(float2 uv) {
    float2 pos = uv / texel;
    float2 t1 = floor(pos - 0.5) + 0.5;
    float2 f = pos - t1;
    float2 w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    float2 w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    float2 w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    float2 w3 = f * f * (-0.5 + 0.5 * f);
    float2 w12 = w1 + w2;
    float2 p0 = (t1 - 1.0) * texel;
    float2 p3 = (t1 + 2.0) * texel;
    float2 p12 = (t1 + w2 / w12) * texel;
    float r = 0.0;
    r += Y(float2(p0.x,  p0.y))  * w0.x  * w0.y;
    r += Y(float2(p12.x, p0.y))  * w12.x * w0.y;
    r += Y(float2(p3.x,  p0.y))  * w3.x  * w0.y;
    r += Y(float2(p0.x,  p12.y)) * w0.x  * w12.y;
    r += Y(float2(p12.x, p12.y)) * w12.x * w12.y;
    r += Y(float2(p3.x,  p12.y)) * w3.x  * w12.y;
    r += Y(float2(p0.x,  p3.y))  * w0.x  * w3.y;
    r += Y(float2(p12.x, p3.y))  * w12.x * w3.y;
    r += Y(float2(p3.x,  p3.y))  * w3.x  * w3.y;
    return r;
}

float4 main(VSOut i) : SV_Target {
    // Extra: con FXAA, en los bordes manda el suavizado; la nitidez, en el resto.
    float fy = 0.0;
    float2 fc = float2(0.5, 0.5);
    if (suave.x > 0.5 && fxaa_nv12(yTex, uvTex, linSamp, i.uv, fy, fc)) {
        return float4(a_rgb(fy, fc, i.pos.xy), 1.0);
    }
    float c = catmull(i.uv);
    float n = Y(i.uv + float2(0.0, -texel.y));
    float s = Y(i.uv + float2(0.0,  texel.y));
    float w = Y(i.uv + float2(-texel.x, 0.0));
    float e = Y(i.uv + float2( texel.x, 0.0));
    float mn = min(c, min(min(n, s), min(e, w)));
    float mx = max(c, max(max(n, s), max(e, w)));
    // CAS: cuanto menos margen hasta 0/1, menos se afila (sin halos ni ruido realzado).
    float amp = sqrt(saturate(min(mn, 1.0 - mx) / max(mx, 1e-5)));
    float peso = amp * (-1.0 / lerp(8.0, 5.0, fuerza));
    float y = saturate((c + peso * (n + s + e + w)) / (1.0 + 4.0 * peso));
    // El escalado Catmull-Rom puede pasarse: lo limitamos a los vecinos.
    y = clamp(y, mn, mx);

    float2 uv = uvTex.Sample(linSamp, croma_uv(yTex, i.uv)).rg;
    return float4(a_rgb(y, uv, i.pos.xy), 1.0);
}
"#;

/// Viveza del color (0 = fiel al stream), en bits de `f32`. La pone la UI.
static VIVEZA: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Extra: viveza del color (0.0 = fiel, 1.0 = máxima). Vale en caliente.
pub fn set_viveza(v: f32) {
    let v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
    VIVEZA.store(v.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

pub fn viveza() -> f32 {
    f32::from_bits(VIVEZA.load(std::sync::atomic::Ordering::Relaxed))
}

/// Extra: brillo (−0,5…0,5), contraste (0,5…1,5) y gamma (0,5…2), en bits de `f32`.
static BRILLO: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static CONTRASTE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000);
static GAMMA: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000);

/// Extra: brillo, contraste y gamma del video (0, 1, 1 = fiel al stream). Vale en caliente.
pub fn set_ajuste(brillo: f32, contraste: f32, gamma: f32) {
    let acotar = |v: f32, min: f32, max: f32, si_no: f32| {
        if v.is_finite() { v.clamp(min, max) } else { si_no }
    };
    let o = std::sync::atomic::Ordering::Relaxed;
    BRILLO.store(acotar(brillo, -0.5, 0.5, 0.0).to_bits(), o);
    CONTRASTE.store(acotar(contraste, 0.5, 1.5, 1.0).to_bits(), o);
    GAMMA.store(acotar(gamma, 0.5, 2.0, 1.0).to_bits(), o);
}

/// (brillo, contraste, gamma) en uso.
pub fn ajuste() -> (f32, f32, f32) {
    let o = std::sync::atomic::Ordering::Relaxed;
    (
        f32::from_bits(BRILLO.load(o)),
        f32::from_bits(CONTRASTE.load(o)),
        f32::from_bits(GAMMA.load(o)),
    )
}

/// Extra: saturación (0…2), temperatura (−1…1), fuerza de la LUT (0…1) y FXAA, en bits de
/// `f32`. Los pone la UI y valen en caliente.
static SATURACION: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000);
static TEMPERATURA: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static LUT_FUERZA: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000);
static FXAA: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Extra: la LUT 3D de Ajustes y un número que cambia con cada una (el sink rehace su textura).
static LUT: std::sync::Mutex<Option<std::sync::Arc<chiaki_media::lut::Cubo>>> =
    std::sync::Mutex::new(None);
static LUT_VERSION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Extra: saturación (1 = igual), temperatura (0 = igual) y FXAA. Vale en caliente.
pub fn set_grado(saturacion: f32, temperatura: f32, fxaa: bool) {
    let o = std::sync::atomic::Ordering::Relaxed;
    let acotar = |v: f32, min: f32, max: f32, si_no: f32| {
        if v.is_finite() {
            v.clamp(min, max)
        } else {
            si_no
        }
    };
    SATURACION.store(acotar(saturacion, 0.0, 2.0, 1.0).to_bits(), o);
    TEMPERATURA.store(acotar(temperatura, -1.0, 1.0, 0.0).to_bits(), o);
    FXAA.store(fxaa, o);
}

/// (saturación, temperatura, FXAA) en uso.
pub fn grado() -> (f32, f32, bool) {
    let o = std::sync::atomic::Ordering::Relaxed;
    (
        f32::from_bits(SATURACION.load(o)),
        f32::from_bits(TEMPERATURA.load(o)),
        FXAA.load(o),
    )
}

/// Extra: la LUT 3D (`None` = sin) y cuánto se nota (0…1). Vale en caliente.
pub fn set_lut(cubo: Option<std::sync::Arc<chiaki_media::lut::Cubo>>, fuerza: f32) {
    let o = std::sync::atomic::Ordering::Relaxed;
    let fuerza = if fuerza.is_finite() { fuerza.clamp(0.0, 1.0) } else { 1.0 };
    LUT_FUERZA.store(fuerza.to_bits(), o);
    let mut actual = LUT.lock().unwrap_or_else(|e| e.into_inner());
    let igual = match (&*actual, &cubo) {
        (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    };
    if !igual {
        *actual = cubo;
        LUT_VERSION.fetch_add(1, o);
    }
}

/// Constantes del cbuffer `Color` (96 bytes) para la colorimetría actual. El tamaño de la LUT
/// va en 0: lo pone quien tenga su textura ([`vista_lut`]).
pub fn constantes_color() -> [f32; 24] {
    let c = chiaki_media::colorimetria::actual();
    let (r, m) = chiaki_media::colorimetria::coeficientes(c);
    let (kr, kb) = c.matriz.kr_kb();
    let (brillo, contraste, gamma) = ajuste();
    let (saturacion, temperatura, fxaa) = grado();
    let fuerza = f32::from_bits(LUT_FUERZA.load(std::sync::atomic::Ordering::Relaxed));
    [
        r[0], r[1], r[2], r[3], m[0], m[1], m[2], m[3], viveza(), 1.0, kr, kb,
        brillo, contraste, gamma, 0.0,
        saturacion, temperatura, 0.0, fuerza,
        if fxaa { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0,
    ]
}

/// Extra: la LUT 3D como textura `R16G16B16A16_UNORM` (x = rojo, y = verde, z = azul).
pub fn crear_lut(
    device: &ID3D11Device,
    cubo: &chiaki_media::lut::Cubo,
) -> SysResult<ID3D11ShaderResourceView> {
    let datos = cubo.rgba16();
    let fila = cubo.tam * 8;
    let desc = D3D11_TEXTURE3D_DESC {
        Width: cubo.tam,
        Height: cubo.tam,
        Depth: cubo.tam,
        MipLevels: 1,
        Format: DXGI_FORMAT_R16G16B16A16_UNORM,
        Usage: D3D11_USAGE_IMMUTABLE,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let inicial = D3D11_SUBRESOURCE_DATA {
        pSysMem: datos.as_ptr().cast(),
        SysMemPitch: fila,
        SysMemSlicePitch: fila * cubo.tam,
    };
    // SAFETY: `datos` mide tam³ × 4 × 2 bytes y vive hasta después de crear la textura.
    unsafe {
        let mut tex: Option<ID3D11Texture3D> = None;
        device.CreateTexture3D(&desc, Some(&inicial), Some(&mut tex))?;
        let tex = tex.ok_or_else(|| SysError::Message("CreateTexture3D(lut): null".into()))?;
        let mut srv: Option<ID3D11ShaderResourceView> = None;
        device.CreateShaderResourceView(&tex, None, Some(&mut srv))?;
        srv.ok_or_else(|| SysError::Message("CreateShaderResourceView(lut): null".into()))
    }
}

/// Extra: la vista de la LUT de Ajustes en este dispositivo y su tamaño (se rehace si cambió).
pub fn vista_lut(
    device: &ID3D11Device,
    shaders: &Shaders,
) -> Option<(ID3D11ShaderResourceView, u32)> {
    let version = LUT_VERSION.load(std::sync::atomic::Ordering::Relaxed);
    let mut guardada = shaders.lut.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((v, vista)) = guardada.as_ref() {
        if *v == version {
            return vista.clone();
        }
    }
    let cubo = LUT.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let vista = cubo.and_then(|c| match crear_lut(device, &c) {
        Ok(v) => {
            tracing::info!("plus: color LUT loaded ({0}x{0}x{0})", c.tam);
            Some((v, c.tam))
        }
        Err(e) => {
            tracing::warn!("plus: could not create the color LUT texture: {e}");
            None
        }
    });
    *guardada = Some((version, vista.clone()));
    vista
}

/// Fuerza de la nitidez (0 = apagada), en bits de `f32`. La pone la UI.
static NITIDEZ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Extra: nitidez estilo FSR/CAS del video (0.0 = apagada, 1.0 = máxima). Vale en caliente.
pub fn set_nitidez(fuerza: f32) {
    let f = if fuerza.is_finite() { fuerza.clamp(0.0, 1.0) } else { 0.0 };
    NITIDEZ.store(f.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

pub fn nitidez() -> f32 {
    f32::from_bits(NITIDEZ.load(std::sync::atomic::Ordering::Relaxed))
}

/// VSR-Interop-Pfad: R8G8B8A8-Textur mit NVCV_RGBA-Bytes — direktes Sampling,
/// kein Swizzle (siehe create_rgba_texture-Kommentar).
const PS_RGBA_PASSTHROUGH_SRC: &str = r#"
Texture2D    rgbaTex : register(t0);
SamplerState linSamp : register(s0);

struct VSOut {
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};

float4 main(VSOut i) : SV_Target {
    float4 t = rgbaTex.Sample(linSamp, i.uv);
    return float4(t.r, t.g, t.b, 1.0);
}
"#;

/// Extra: RGBA ya convertido (RTX Video, Maxine) con el brillo, el contraste y la gamma de
/// Ajustes, como el camino NV12. Solo en SDR: la salida HDR10 de RTX Video (PQ) va tal cual.
const PS_RGBA_AJUSTE_SRC: &str = r#"
Texture2D    rgbaTex : register(t0);
SamplerState linSamp : register(s0);

struct VSOut {
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};

float4 main(VSOut i) : SV_Target {
    float3 rgb = rgbaTex.Sample(linSamp, i.uv).rgb;
    rgb = saturate((rgb - 0.5) * ajuste.y + 0.5 + ajuste.x);
    if (abs(ajuste.z - 1.0) > 0.001 && ajuste.z > 0.0) {
        rgb = pow(rgb, 1.0 / ajuste.z);
    }
    return float4(gradear(rgb), 1.0);
}
"#;

/// Extra: HDR10 (PQ, BT.2020): YUV de 10 bits → R'G'B' PQ, PQ → nits, y PQ → SDR para un monitor
/// sin HDR (BT.2408: el blanco de referencia de 203 nits es el blanco SDR; sobre la luminancia,
/// lineal hasta 0,75 del blanco y de ahí Reinhard extendido hasta el pico del contenido, con la
/// misma pendiente en la rodilla; BT.2020 → BT.709; sRGB).
const HDR_HLSL: &str = r#"
cbuffer Hdr : register(b2) {
    float4 hrango; // yoff, yescala, cescala, coff (10 bits dentro de 16)
    float4 hmat;   // cr_v, cg_u, cg_v, cb_u (BT.2020)
    float4 tono;   // blanco SDR (nits), pico del contenido (nits), -, -
};

float3 yuv_pq(float y, float2 c) {
    float yy = (y - hrango.x) * hrango.y;
    float2 uv = (c - hrango.w) * hrango.z;
    return saturate(float3(yy + hmat.x * uv.y,
                           yy - hmat.y * uv.x - hmat.z * uv.y,
                           yy + hmat.w * uv.x));
}

float3 pq_a_nits(float3 e) {
    const float m1 = 0.1593017578125;
    const float m2 = 78.84375;
    const float c1 = 0.8359375;
    const float c2 = 18.8515625;
    const float c3 = 18.6875;
    float3 p = pow(max(e, 0.0), 1.0 / m2);
    return 10000.0 * pow(max(p - c1, 0.0) / (c2 - c3 * p), 1.0 / m1);
}

float3 a_srgb(float3 l) {
    float3 bajo = 12.92 * l;
    float3 alto = 1.055 * pow(max(l, 0.0), 1.0 / 2.4) - 0.055;
    return float3(l.r <= 0.0031308 ? bajo.r : alto.r,
                  l.g <= 0.0031308 ? bajo.g : alto.g,
                  l.b <= 0.0031308 ? bajo.b : alto.b);
}

// Lineal hasta la rodilla; arriba, Reinhard extendido que llega a 1 en `w` (el pico).
float curva_tono(float x, float w) {
    const float k = 0.75;
    if (x <= k) {
        return x;
    }
    float u = (x - k) / (1.0 - k);
    float u_max = max((w - k) / (1.0 - k), 1e-3);
    return k + (1.0 - k) * u * (1.0 + u / (u_max * u_max)) / (1.0 + u);
}

float3 pq_a_sdr(float3 e) {
    float3 n = pq_a_nits(e);
    float3 l = float3(dot(float3( 1.6605, -0.5876, -0.0728), n),
                      dot(float3(-0.1246,  1.1329, -0.0083), n),
                      dot(float3(-0.0182, -0.1006,  1.1187), n));
    l = max(l, 0.0) / tono.x;
    float lum = dot(l, float3(0.2126, 0.7152, 0.0722));
    float w = max(tono.y / tono.x, 1.0);
    float lm = curva_tono(lum, w);
    if (lum > 0.0) {
        l *= lm / lum;
    }
    return a_srgb(saturate(l));
}

float2 croma_uv_hdr(Texture2D luma, float2 uv) {
    uint w, h;
    luma.GetDimensions(w, h);
    return uv + float2(0.5 / float(w), 0.0);
}

struct VSOut {
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};
"#;

/// Extra: P010 → PQ tal cual (swapchain HDR10).
const PS_P010_PQ_SRC: &str = r#"
Texture2D    yTex    : register(t0);
Texture2D    uvTex   : register(t1);
SamplerState linSamp : register(s0);
float4 main(VSOut i) : SV_Target {
    float y = yTex.Sample(linSamp, i.uv).r;
    float2 c = uvTex.Sample(linSamp, croma_uv_hdr(yTex, i.uv)).rg;
    return float4(yuv_pq(y, c), 1.0);
}
"#;

/// Extra: P010 → SDR con tone mapping (monitor sin HDR).
const PS_P010_SDR_SRC: &str = r#"
Texture2D    yTex    : register(t0);
Texture2D    uvTex   : register(t1);
SamplerState linSamp : register(s0);
float4 main(VSOut i) : SV_Target {
    float y = yTex.Sample(linSamp, i.uv).r;
    float2 c = uvTex.Sample(linSamp, croma_uv_hdr(yTex, i.uv)).rg;
    return float4(pq_a_sdr(yuv_pq(y, c)), 1.0);
}
"#;

/// Extra: RGB PQ/BT.2020 (salida HDR10 de RTX Video) → SDR con tone mapping.
const PS_PQ_SDR_SRC: &str = r#"
Texture2D    rgbaTex : register(t0);
SamplerState linSamp : register(s0);
float4 main(VSOut i) : SV_Target {
    return float4(pq_a_sdr(rgbaTex.Sample(linSamp, i.uv).rgb), 1.0);
}
"#;

/// Extra: constantes del cbuffer `Hdr` (48 bytes): YUV de rango de TV (P010 o NV12), matriz
/// BT.2020, blanco SDR de 203 nits (BT.2408) y 1000 nits de pico del contenido.
pub fn constantes_hdr(diez_bits: bool) -> [f32; 12] {
    // P010: los 10 bits van arriba de la palabra de 16 (R16_UNORM → código·64/65535); NV12:
    // código/255.
    let n = |c10: f32| {
        if diez_bits {
            c10 * 64.0 / 65535.0
        } else {
            (c10 / 4.0) / 255.0
        }
    };
    let (y0, y1) = (n(64.0), n(940.0));
    let c_medio = n(512.0);
    let c_media_escala = n(448.0);
    let (kr, kb) = (0.2627f32, 0.0593f32);
    let kg = 1.0 - kr - kb;
    [
        y0,
        1.0 / (y1 - y0),
        0.5 / c_media_escala,
        c_medio,
        2.0 * (1.0 - kr),
        2.0 * kb * (1.0 - kb) / kg,
        2.0 * kr * (1.0 - kr) / kg,
        2.0 * (1.0 - kb),
        203.0,
        1000.0,
        0.0,
        0.0,
    ]
}

pub struct Shaders {
    pub vs: ID3D11VertexShader,
    pub ps_nv12: ID3D11PixelShader,
    pub ps_bgra: ID3D11PixelShader,
    pub sampler: ID3D11SamplerState,
    /// Extra: NV12 con escalado Catmull-Rom + CAS, y su constante (texel, fuerza).
    pub ps_nv12_cas: ID3D11PixelShader,
    pub nitidez_cb: ID3D11Buffer,
    /// Extra: constantes de color (matriz, rango, viveza, tramado).
    pub color_cb: ID3D11Buffer,
    /// Extra: RGBA con brillo, contraste y gamma (ver [`PS_RGBA_AJUSTE_SRC`]).
    pub ps_rgba_ajuste: ID3D11PixelShader,
    /// Extra: HDR10 (ver [`HDR_HLSL`]) y sus constantes.
    pub ps_p010_pq: ID3D11PixelShader,
    pub ps_p010_sdr: ID3D11PixelShader,
    pub ps_pq_sdr: ID3D11PixelShader,
    pub hdr_cb: ID3D11Buffer,
    /// Extra: la textura de la LUT de Ajustes y la versión de la que salió (ver [`vista_lut`]).
    pub lut: std::sync::Mutex<Option<(u64, Option<(ID3D11ShaderResourceView, u32)>)>>,
}

pub fn create_shaders(device: &ID3D11Device) -> SysResult<Shaders> {
    unsafe {
        let compile = |src: &str, target: &str| -> SysResult<ID3DBlob> {
            let mut blob: Option<ID3DBlob> = None;
            let mut err: Option<ID3DBlob> = None;
            let hr = D3DCompile(
                src.as_ptr().cast(),
                src.len(),
                PCSTR::null(),
                None,
                None::<&ID3DInclude>,
                PCSTR(b"main\0".as_ptr()),
                PCSTR(format!("{target}\0").as_ptr()),
                0,
                0,
                &mut blob,
                Some(&mut err),
            );
            if hr.is_err() {
                let msg = err
                    .map(|e| {
                        let ptr = e.GetBufferPointer() as *const u8;
                        let len = e.GetBufferSize();
                        String::from_utf8_lossy(std::slice::from_raw_parts(ptr, len)).into_owned()
                    })
                    .unwrap_or_default();
                return Err(SysError::ShaderCompile(format!("{target}: {msg}")));
            }
            blob.ok_or_else(|| SysError::ShaderCompile(format!("{target}: no blob")))
        };

        let vs_blob = compile(VS_SRC, "vs_5_0")?;
        let mut vs: Option<ID3D11VertexShader> = None;
        device.CreateVertexShader(
            std::slice::from_raw_parts(
                vs_blob.GetBufferPointer() as *const u8,
                vs_blob.GetBufferSize(),
            ),
            None::<&ID3D11ClassLinkage>,
            Some(&mut vs),
        )?;
        let ps_nv12_blob = compile(&format!("{COLOR_HLSL}{PS_NV12_SRC}"), "ps_5_0")?;
        let mut ps_nv12: Option<ID3D11PixelShader> = None;
        device.CreatePixelShader(
            std::slice::from_raw_parts(
                ps_nv12_blob.GetBufferPointer() as *const u8,
                ps_nv12_blob.GetBufferSize(),
            ),
            None::<&ID3D11ClassLinkage>,
            Some(&mut ps_nv12),
        )?;
        // Extra: shaders HDR10 (el HDR de la PS5 y la salida HDR de RTX Video).
        let crear_ps = |src: &str| -> SysResult<ID3D11PixelShader> {
            let blob = compile(&format!("{HDR_HLSL}{src}"), "ps_5_0")?;
            let mut ps: Option<ID3D11PixelShader> = None;
            device.CreatePixelShader(
                std::slice::from_raw_parts(blob.GetBufferPointer() as *const u8, blob.GetBufferSize()),
                None::<&ID3D11ClassLinkage>,
                Some(&mut ps),
            )?;
            ps.ok_or_else(|| SysError::Message("CreatePixelShader(hdr): null".into()))
        };
        let ps_p010_pq = crear_ps(PS_P010_PQ_SRC)?;
        let ps_p010_sdr = crear_ps(PS_P010_SDR_SRC)?;
        let ps_pq_sdr = crear_ps(PS_PQ_SDR_SRC)?;
        // Extra: RGBA con los ajustes de Ajustes (brillo, contraste, gamma).
        let ajuste_blob = compile(&format!("{COLOR_HLSL}{PS_RGBA_AJUSTE_SRC}"), "ps_5_0")?;
        let mut ps_rgba_ajuste: Option<ID3D11PixelShader> = None;
        device.CreatePixelShader(
            std::slice::from_raw_parts(
                ajuste_blob.GetBufferPointer() as *const u8,
                ajuste_blob.GetBufferSize(),
            ),
            None::<&ID3D11ClassLinkage>,
            Some(&mut ps_rgba_ajuste),
        )?;
        let ps_bgra_blob = compile(PS_RGBA_PASSTHROUGH_SRC, "ps_5_0")?;
        let mut ps_bgra: Option<ID3D11PixelShader> = None;
        device.CreatePixelShader(
            std::slice::from_raw_parts(
                ps_bgra_blob.GetBufferPointer() as *const u8,
                ps_bgra_blob.GetBufferSize(),
            ),
            None::<&ID3D11ClassLinkage>,
            Some(&mut ps_bgra),
        )?;

        let cas_blob = compile(&format!("{COLOR_HLSL}{PS_NV12_CAS_SRC}"), "ps_5_0")?;
        let mut ps_nv12_cas: Option<ID3D11PixelShader> = None;
        device.CreatePixelShader(
            std::slice::from_raw_parts(
                cas_blob.GetBufferPointer() as *const u8,
                cas_blob.GetBufferSize(),
            ),
            None::<&ID3D11ClassLinkage>,
            Some(&mut ps_nv12_cas),
        )?;
        let cb_desc = D3D11_BUFFER_DESC {
            ByteWidth: 16,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            ..Default::default()
        };
        let mut nitidez_cb: Option<ID3D11Buffer> = None;
        device.CreateBuffer(&cb_desc, None, Some(&mut nitidez_cb))?;
        // Extra: constantes HDR (48 bytes).
        let mut hdr_cb: Option<ID3D11Buffer> = None;
        device.CreateBuffer(&D3D11_BUFFER_DESC { ByteWidth: 48, ..cb_desc }, None, Some(&mut hdr_cb))?;
        let mut color_cb: Option<ID3D11Buffer> = None;
        device.CreateBuffer(
            &D3D11_BUFFER_DESC {
                ByteWidth: 96,
                ..cb_desc
            },
            None,
            Some(&mut color_cb),
        )?;

        let sampler_desc = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            MipLODBias: 0.0,
            MaxAnisotropy: 1,
            ComparisonFunc: D3D11_COMPARISON_ALWAYS,
            BorderColor: [0.0, 0.0, 0.0, 0.0],
            MinLOD: 0.0,
            MaxLOD: f32::MAX,
        };
        let mut sampler: Option<ID3D11SamplerState> = None;
        device.CreateSamplerState(&sampler_desc, Some(&mut sampler))?;

        Ok(Shaders {
            vs: vs.ok_or_else(|| SysError::Message("CreateVertexShader: null".into()))?,
            ps_nv12: ps_nv12
                .ok_or_else(|| SysError::Message("CreatePixelShader(nv12): null".into()))?,
            ps_bgra: ps_bgra
                .ok_or_else(|| SysError::Message("CreatePixelShader(bgra): null".into()))?,
            sampler: sampler.ok_or_else(|| SysError::Message("CreateSamplerState: null".into()))?,
            ps_nv12_cas: ps_nv12_cas
                .ok_or_else(|| SysError::Message("CreatePixelShader(nv12 cas): null".into()))?,
            nitidez_cb: nitidez_cb
                .ok_or_else(|| SysError::Message("CreateBuffer(sharpness): null".into()))?,
            color_cb: color_cb
                .ok_or_else(|| SysError::Message("CreateBuffer(color): null".into()))?,
            ps_rgba_ajuste: ps_rgba_ajuste
                .ok_or_else(|| SysError::Message("CreatePixelShader(rgba adjust): null".into()))?,
            ps_p010_pq,
            ps_p010_sdr,
            ps_pq_sdr,
            hdr_cb: hdr_cb.ok_or_else(|| SysError::Message("CreateBuffer(hdr): null".into()))?,
            lut: std::sync::Mutex::new(None),
        })
    }
}

/// Was gezeichnet wird: NV12 (Y/UV-SRVs, CPU-Upload oder D3D11VA-Kopie) oder
/// RGBA (VSR-Interop, direktes Sampling).
pub enum DrawSource<'a> {
    Nv12(&'a ID3D11ShaderResourceView, &'a ID3D11ShaderResourceView),
    Rgba(&'a ID3D11ShaderResourceView),
    /// Extra: YUV HDR10 (PQ, BT.2020) en P010 (`true`, D3D11VA) o en NV12 de 8 bits (`false`, la
    /// ruta por CPU): tal cual en una swapchain HDR10, con tone mapping en SDR.
    YuvPq(&'a ID3D11ShaderResourceView, &'a ID3D11ShaderResourceView, bool),
    /// Extra: RGB PQ/BT.2020 (salida HDR10 de RTX Video): tal cual en HDR10, con tone mapping en
    /// SDR.
    RgbaPq(&'a ID3D11ShaderResourceView),
}

/// Skalierungsmodus (C: window_type — identisch zur gpui-VideoSurface).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ZoomMode {
    #[default]
    Fit,
    Zoom,
    Stretch,
}

/// Fullscreen-Dreieck + Letterbox-Viewport + Draw + Present. Läuft
/// ausschließlich im Render-Thread.
///
/// `sync_interval`: 0 = Present ohne Sync (Default, niedrigste Latenz);
/// 1 = am Display-Takt (settings/vsync, „Vertical sync") — rückt den
/// Inhaltswechsel auf Vblank-Grenzen, kostet bis zu ein Refresh-Intervall
/// Latenz.
///
/// `zoom_factor` (settings/zoom_factor, 0 = aus): bei ZoomMode::Zoom wird
/// statt der füllenden Skala die **Fit-Skala × Faktor** verwendet
/// („Benutzerdefinierter Zoom" — Faktor ≥ 1 croppt um den Overhang);
/// Fit/Stretch sind unverändert.
pub fn draw_and_present(
    d3d: &D3d11,
    shaders: &Shaders,
    source: DrawSource<'_>,
    video_size: (u32, u32),
    zoom: ZoomMode,
    zoom_factor: f32,
    sync_interval: u32,
) -> SysResult<()> {
    let (vw, vh) = (video_size.0.max(1) as f32, video_size.1.max(1) as f32);
    let (ww, wh) = (d3d.width.max(1) as f32, d3d.height.max(1) as f32);

    // Viewport-Mathe wie VideoSurface.paint (Fit/Zoom/Stretch).
    let (vp_x, vp_y, vp_w, vp_h) = match zoom {
        ZoomMode::Stretch => (0.0f32, 0.0f32, ww, wh),
        ZoomMode::Fit => {
            let scale = (ww / vw).min(wh / vh);
            // Apenas mayor que 1:1 (p. ej. la salida de la superresolución AMD, que ya tiene
            // el tamaño de la ventana): 1:1 exacto y en píxeles enteros, para que el muestreo
            // no mezcle vecinos.
            let exacto = (1.0..1.005).contains(&scale);
            let scale = if exacto { 1.0 } else { scale };
            let (w, h) = (vw * scale, vh * scale);
            let (x, y) = ((ww - w) / 2.0, (wh - h) / 2.0);
            if exacto {
                (x.floor(), y.floor(), w, h)
            } else {
                (x, y, w, h)
            }
        }
        ZoomMode::Zoom => {
            let scale = if zoom_factor > 1.0 {
                (ww / vw).min(wh / vh) * zoom_factor
            } else {
                (ww / vw).max(wh / vh)
            };
            let (w, h) = (vw * scale, vh * scale);
            ((ww - w) / 2.0, (wh - h) / 2.0, w, h)
        }
    };

    unsafe {
        let black = [0.0f32, 0.0, 0.0, 1.0];
        if let Some(rtv) = &d3d.render_target {
            d3d.context.ClearRenderTargetView(rtv, &black);
            let viewport = D3D11_VIEWPORT {
                TopLeftX: vp_x,
                TopLeftY: vp_y,
                Width: vp_w,
                Height: vp_h,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            let scissor = RECT {
                left: 0,
                top: 0,
                right: d3d.width as i32,
                bottom: d3d.height as i32,
            };
            d3d.context
                .OMSetRenderTargets(Some(&[Some(rtv.clone())]), None::<&ID3D11DepthStencilView>);
            d3d.context.RSSetViewports(Some(&[viewport]));
            d3d.context.RSSetScissorRects(Some(&[scissor]));
            d3d.context.RSSetState(Some(&d3d.rasterizer));
            d3d.context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            d3d.context.VSSetShader(Some(&shaders.vs), None);
            let fuerza = nitidez();
            // Extra: también con RGBA en SDR (brillo, contraste y gamma de Ajustes).
            if matches!(source, DrawSource::Nv12(..)) || !d3d.hdr10 {
                let mut k = constantes_color();
                // Extra: la LUT de Ajustes (t2, con el mismo muestreo lineal en s1).
                let lut = vista_lut(&d3d.device, shaders);
                k[18] = lut.as_ref().map_or(0.0, |(_, tam)| *tam as f32);
                d3d.context
                    .UpdateSubresource(&shaders.color_cb, 0, None, k.as_ptr().cast(), 0, 0);
                d3d.context.PSSetConstantBuffers(1, Some(&[Some(shaders.color_cb.clone())]));
                d3d.context
                    .PSSetShaderResources(2, Some(&[lut.map(|(v, _)| v)]));
                d3d.context.PSSetSamplers(1, Some(&[Some(shaders.sampler.clone())]));
            }
            let ps = match source {
                DrawSource::Nv12(..) if fuerza > 0.0 => {
                    let k: [f32; 4] = [1.0 / vw, 1.0 / vh, fuerza, 0.0];
                    d3d.context.UpdateSubresource(
                        &shaders.nitidez_cb,
                        0,
                        None,
                        k.as_ptr().cast(),
                        0,
                        0,
                    );
                    d3d.context
                        .PSSetConstantBuffers(0, Some(&[Some(shaders.nitidez_cb.clone())]));
                    &shaders.ps_nv12_cas
                }
                DrawSource::Nv12(..) => &shaders.ps_nv12,
                // Extra: en SDR con los ajustes; en HDR10 (PQ) tal cual.
                DrawSource::Rgba(..) if !d3d.hdr10 => &shaders.ps_rgba_ajuste,
                DrawSource::Rgba(..) => &shaders.ps_bgra,
                // Extra: HDR10 tal cual en una swapchain HDR10; si no, a SDR.
                DrawSource::YuvPq(..) if d3d.hdr10 => &shaders.ps_p010_pq,
                DrawSource::YuvPq(..) => &shaders.ps_p010_sdr,
                DrawSource::RgbaPq(..) if d3d.hdr10 => &shaders.ps_bgra,
                DrawSource::RgbaPq(..) => &shaders.ps_pq_sdr,
            };
            let hdr = match source {
                DrawSource::YuvPq(_, _, diez) => Some(diez),
                DrawSource::RgbaPq(..) => Some(true),
                _ => None,
            };
            if let Some(diez) = hdr {
                let k = constantes_hdr(diez);
                d3d.context
                    .UpdateSubresource(&shaders.hdr_cb, 0, None, k.as_ptr().cast(), 0, 0);
                d3d.context.PSSetConstantBuffers(2, Some(&[Some(shaders.hdr_cb.clone())]));
            }
            d3d.context.PSSetShader(Some(ps), None);
            d3d.context.PSSetSamplers(0, Some(&[Some(shaders.sampler.clone())]));
            match source {
                DrawSource::Nv12(srv_y, srv_uv) | DrawSource::YuvPq(srv_y, srv_uv, _) => {
                    d3d.context
                        .PSSetShaderResources(0, Some(&[Some(srv_y.clone()), Some(srv_uv.clone())]));
                }
                DrawSource::Rgba(srv) | DrawSource::RgbaPq(srv) => {
                    d3d.context
                        .PSSetShaderResources(0, Some(&[Some(srv.clone()), None]));
                }
            }
            d3d.context.Draw(3, 0);
            // Extra: «Pantalla grande en VR» (chiaki-vr): el cuadro ya dibujado, también para
            // el visor (copia en la GPU; solo en SDR y solo con el visor pedido).
            if chiaki_vr::activo() && !d3d.hdr10 {
                let parte = chiaki_vr::recorte((d3d.width, d3d.height), (vp_x, vp_y, vp_w, vp_h));
                if let (Ok(buf), Some(parte)) = (d3d.swap_chain.GetBuffer::<ID3D11Texture2D>(0), parte) {
                    chiaki_vr::entregar(&d3d.device, &d3d.context, &buf, parte);
                }
            }
            d3d.context.Flush();
        }
        let sin_espera = sync_interval == 0
            && d3d.tearing
            && TEARING.load(std::sync::atomic::Ordering::Relaxed);
        let flags = if sin_espera { DXGI_PRESENT_ALLOW_TEARING } else { DXGI_PRESENT(0) };
        d3d.swap_chain.Present(sync_interval, flags).ok()?;
    }
    Ok(())
}

/// Device-Removed-Grund abfragen (für Log/Fallback). `None` = Device ok.
pub fn device_removed_reason(device: &ID3D11Device) -> Option<String> {
    unsafe {
        let hr = device.GetDeviceRemovedReason();
        if hr.is_ok() {
            None
        } else {
            Some(format!("{}", hr.unwrap_err()))
        }
    }
}

/// Roh-Pointer für FFmpeg-D3D11VA (AVD3D11VADeviceContext.device).
pub fn device_raw(d3d: &D3d11) -> *mut c_void {
    d3d.device.as_raw() as *mut c_void
}

/// Roh-Pointer für FFmpeg-D3D11VA (AVD3D11VADeviceContext.device_context).
pub fn context_raw(d3d: &D3d11) -> *mut c_void {
    d3d.context.as_raw() as *mut c_void
}

#[cfg(test)]
mod pruebas_shaders {
    use super::*;

    /// Los shaders del sink se compilan al arrancar: aquí se compilan todos (con el croma
    /// «left» y el CAS) para que un error de HLSL no llegue a la app.
    #[test]
    fn todos_los_shaders_compilan() {
        // SAFETY: dispositivo D3D11 de prueba, sin ventana.
        unsafe {
            let mut device: Option<ID3D11Device> = None;
            let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
            D3D11CreateDevice(
                None::<&IDXGIAdapter>,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )
            .expect("D3D11");
            let device = device.expect("dispositivo");
            create_shaders(&device).expect("los shaders deben compilar");
        }
    }
}
