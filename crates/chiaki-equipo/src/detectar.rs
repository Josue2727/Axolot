//! Qué puede hacer este PC. Todo se pregunta a Windows (sin listas de modelos) y nada tarda:
//! lo más lento es crear un dispositivo D3D11 en la GPU para preguntarle por su decodificador,
//! y eso se hace una sola vez por proceso (la GPU no cambia con Axolot abierto; la pantalla y la
//! red sí, y se miran cada vez).

use std::sync::OnceLock;
use std::time::Instant;

use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS, HMODULE};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_DECODER_PROFILE_H264_VLD_NOFGT,
    D3D11_DECODER_PROFILE_HEVC_VLD_MAIN, D3D11_DECODER_PROFILE_HEVC_VLD_MAIN10, D3D11_SDK_VERSION,
    D3D11_VIDEO_DECODER_DESC, D3D11CreateDevice, ID3D11Device, ID3D11VideoDevice,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_NV12, DXGI_FORMAT_P010};
use windows::Win32::Graphics::Dxgi::IDXGIAdapter;
use windows::Win32::Graphics::Gdi::{
    DEVMODEW, DISPLAY_DEVICE_ATTACHED_TO_DESKTOP, DISPLAY_DEVICEW, ENUM_CURRENT_SETTINGS,
    EnumDisplayDevicesW, EnumDisplaySettingsW,
};
use windows::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
    GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses, IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211,
    IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::core::{GUID, Interface, PCWSTR};

use crate::{Decodifica, Equipo, Fabricante, Gpu, Pantalla, Red};

/// Mira este PC (unas decenas de ms; lo más lento es preguntar a la GPU).
pub fn detectar() -> Equipo {
    let inicio = Instant::now();
    let rtx = chiaki_nvidia::resumen::resumen();
    let (gpu, decodifica) = gpu_y_decodificador();
    let e = Equipo {
        gpu,
        decodifica,
        hilos: std::thread::available_parallelism().map_or(1, |n| n.get() as u32),
        ram_mib: ram_mib(),
        pantalla: pantalla(),
        red: red(),
        rtx_vsr: rtx.rtx_vsr(),
        rtx_hdr: rtx.rtx_hdr(),
        whisper_gpu: false,
    };
    tracing::info!(
        "plus: this PC: {e:?} (looked up in {} ms)",
        inicio.elapsed().as_millis()
    );
    e
}

fn gpu_y_decodificador() -> (Option<Gpu>, Decodifica) {
    static GPU: OnceLock<(Option<Gpu>, Decodifica)> = OnceLock::new();
    GPU.get_or_init(mirar_gpu).clone()
}

fn mirar_gpu() -> (Option<Gpu>, Decodifica) {
    let Some((crudo, info)) = chiaki_nvidia::adaptador::adaptador_preferido() else {
        // Sin GPU de verdad (máquina virtual, adaptador básico): decodifica el procesador.
        return (None, Decodifica::default());
    };
    // SAFETY: `adaptador_preferido` entrega un IDXGIAdapter1 con una referencia para quien
    // llama; se adopta (y se suelta al salir). IDXGIAdapter1 hereda de IDXGIAdapter.
    let adaptador = unsafe { IDXGIAdapter::from_raw(crudo) };
    let fabricante = if info.es_nvidia() {
        Fabricante::Nvidia
    } else if info.es_amd() {
        Fabricante::Amd
    } else if info.fabricante == 0x8086 {
        Fabricante::Intel
    } else {
        Fabricante::Otro
    };
    let gpu = Gpu {
        nombre: info.nombre.clone(),
        fabricante,
        vram_mib: info.vram_mib,
    };
    (Some(gpu), decodificador(&adaptador))
}

fn dispositivo(a: &IDXGIAdapter) -> Option<ID3D11Device> {
    let mut d = None;
    // SAFETY: dispositivo de prueba en el adaptador elegido; se suelta al salir.
    unsafe {
        D3D11CreateDevice(
            a,
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut d),
            None,
            None,
        )
        .ok()?;
    }
    d
}

/// Qué decodifica la GPU (DXVA en D3D11, lo mismo que usa ffmpeg con d3d11va) y hasta qué
/// tamaño.
fn decodificador(a: &IDXGIAdapter) -> Decodifica {
    let Some(video) = dispositivo(a).and_then(|d| d.cast::<ID3D11VideoDevice>().ok()) else {
        return Decodifica::default();
    };
    // SAFETY: consultas sobre un dispositivo de video vivo.
    let perfiles: Vec<GUID> = unsafe {
        (0..video.GetVideoDecoderProfileCount())
            .filter_map(|i| video.GetVideoDecoderProfile(i).ok())
            .collect()
    };
    let hasta = |perfil: GUID, formato: DXGI_FORMAT| -> Option<u32> {
        if !perfiles.contains(&perfil) {
            return None;
        }
        // SAFETY: igual que arriba; `perfil` vive durante la llamada.
        let sale = unsafe { video.CheckVideoDecoderFormat(&perfil, formato) };
        if !sale.is_ok_and(|b| b.as_bool()) {
            return None;
        }
        [(3840, 2160), (1920, 1080), (1280, 720)]
            .into_iter()
            .find(|&(ancho, alto)| {
                let desc = D3D11_VIDEO_DECODER_DESC {
                    Guid: perfil,
                    SampleWidth: ancho,
                    SampleHeight: alto,
                    OutputFormat: formato,
                };
                // SAFETY: igual que arriba; `desc` vive durante la llamada.
                unsafe { video.GetVideoDecoderConfigCount(&desc) }.is_ok_and(|n| n > 0)
            })
            .map(|(_, alto)| alto)
    };
    Decodifica {
        h264: hasta(D3D11_DECODER_PROFILE_H264_VLD_NOFGT, DXGI_FORMAT_NV12),
        hevc: hasta(D3D11_DECODER_PROFILE_HEVC_VLD_MAIN, DXGI_FORMAT_NV12),
        hevc10: hasta(D3D11_DECODER_PROFILE_HEVC_VLD_MAIN10, DXGI_FORMAT_P010),
    }
}

fn ram_mib() -> u64 {
    let mut m = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: `m` lleva su tamaño puesto.
    match unsafe { GlobalMemoryStatusEx(&mut m) } {
        Ok(()) => m.ullTotalPhys / (1024 * 1024),
        Err(_) => 0,
    }
}

/// La pantalla con más píxeles de las que forman el escritorio (Axolot puede ir en cualquiera,
/// y en la más grande es donde más se nota).
fn pantalla() -> Option<Pantalla> {
    let mut mejor: Option<Pantalla> = None;
    for i in 0.. {
        let mut dd = DISPLAY_DEVICEW {
            cb: size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        };
        // SAFETY: `dd` lleva su tamaño puesto.
        if !unsafe { EnumDisplayDevicesW(PCWSTR::null(), i, &mut dd, 0) }.as_bool() {
            break;
        }
        if dd.StateFlags.0 & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP.0 == 0 {
            continue;
        }
        let mut dm = DEVMODEW {
            dmSize: size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        // SAFETY: `DeviceName` termina en 0 y `dm` lleva su tamaño puesto.
        let ok = unsafe {
            EnumDisplaySettingsW(
                PCWSTR(dd.DeviceName.as_ptr()),
                ENUM_CURRENT_SETTINGS,
                &mut dm,
            )
        };
        if !ok.as_bool() || dm.dmPelsWidth == 0 || dm.dmPelsHeight == 0 {
            continue;
        }
        let p = Pantalla {
            ancho: dm.dmPelsWidth,
            alto: dm.dmPelsHeight,
            hz: dm.dmDisplayFrequency,
        };
        let pixeles = |p: &Pantalla| u64::from(p.ancho) * u64::from(p.alto);
        if mejor.as_ref().is_none_or(|m| pixeles(&p) > pixeles(m)) {
            mejor = Some(p);
        }
    }
    mejor
}

/// Cable o Wi‑Fi: de las conexiones activas con puerta de enlace, la que tiene cable gana
/// (Windows la prefiere). Cada una: (tipo de interfaz, velocidad de subida en bit/s).
pub fn red_de(conexiones: &[(u32, u64)]) -> Red {
    let mbps = |bps: u64| if bps == u64::MAX { 0 } else { bps / 1_000_000 };
    let mas_rapida = |tipo: u32| {
        conexiones
            .iter()
            .filter(|(t, _)| *t == tipo)
            .map(|&(_, bps)| mbps(bps))
            .max()
    };
    if let Some(mbps) = mas_rapida(IF_TYPE_ETHERNET_CSMACD) {
        Red::Cable { mbps }
    } else if let Some(mbps) = mas_rapida(IF_TYPE_IEEE80211) {
        Red::WiFi { mbps }
    } else {
        Red::Desconocida
    }
}

fn red() -> Red {
    let flags = GAA_FLAG_INCLUDE_GATEWAYS
        | GAA_FLAG_SKIP_ANYCAST
        | GAA_FLAG_SKIP_MULTICAST
        | GAA_FLAG_SKIP_DNS_SERVER;
    let mut tam: u32 = 16 * 1024;
    // u64 para que la lista quede alineada a 8.
    let mut buf: Vec<u64> = Vec::new();
    for _ in 0..3 {
        buf.resize((tam as usize).div_ceil(8), 0);
        let lista = buf.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        // SAFETY: `buf` tiene `tam` bytes; 0 = IPv4 e IPv6.
        let r = unsafe { GetAdaptersAddresses(0, flags, None, Some(lista), &mut tam) };
        if r == ERROR_BUFFER_OVERFLOW.0 {
            continue;
        }
        if r != ERROR_SUCCESS.0 {
            return Red::Desconocida;
        }
        let mut conexiones = Vec::new();
        let mut p = lista.cast_const();
        while !p.is_null() {
            // SAFETY: nodo de la lista que Windows escribió en `buf`, que sigue vivo.
            let a = unsafe { &*p };
            if a.OperStatus == IfOperStatusUp && !a.FirstGatewayAddress.is_null() {
                conexiones.push((a.IfType, a.TransmitLinkSpeed));
            }
            p = a.Next.cast_const();
        }
        return red_de(&conexiones);
    }
    Red::Desconocida
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_cable_gana_al_wifi() {
        let wifi = (IF_TYPE_IEEE80211, 866_000_000);
        let cable = (IF_TYPE_ETHERNET_CSMACD, 1_000_000_000);
        assert_eq!(red_de(&[wifi, cable]), Red::Cable { mbps: 1000 });
        assert_eq!(red_de(&[wifi]), Red::WiFi { mbps: 866 });
        // Velocidad desconocida.
        assert_eq!(
            red_de(&[(IF_TYPE_IEEE80211, u64::MAX)]),
            Red::WiFi { mbps: 0 }
        );
        // Túneles y demás no cuentan.
        assert_eq!(red_de(&[(131, 100_000_000)]), Red::Desconocida);
        assert_eq!(red_de(&[]), Red::Desconocida);
    }

    /// En este PC de verdad: no falla y da valores con sentido (en CI puede no haber GPU).
    #[test]
    fn mira_este_pc() {
        let e = detectar();
        println!("{e:?}");
        assert!(e.hilos >= 1);
        if let Some(p) = e.pantalla {
            assert!(p.ancho > 0 && p.alto > 0);
        }
        if e.gpu.is_some() {
            // Cualquier GPU desde ~2008 decodifica H.264 por DXVA.
            assert!(e.decodifica.h264.is_some(), "{e:?}");
        }
    }
}
