// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: módulo nuevo de Axolot (lo movido viene de chiaki-ui/src/backend/discovery.rs).
//! Las direcciones de difusión de cada red real del equipo (cable o Wi-Fi): `ip | !máscara`.
//! Con varios adaptadores (VirtualBox, VPN, Docker) Windows y Linux mandan 255.255.255.255 por
//! uno solo, y si no es el de la consola, la consola no aparece. Lo usan la búsqueda de la
//! pantalla de inicio y la del control → PS5 del visor de capturadora ([`crate::consola`]).

use std::net::{IpAddr, SocketAddr};

/// Port des C++ discoverymanager.cpp (Windows-Zweig): Subnetz-Broadcast-
/// Adressen aller echten Ethernet/WLAN-Adapter via `GetAdaptersInfo`
/// (`ip | !mask`). Virtuelle/sonstige Adapter (VirtualBox, VPN, Loopback)
/// werden wie im C++ über den Typ gefiltert (Ethernet=6, 802.11=71).
/// Fehler führen zu einer leeren Liste (Limited Broadcast bleibt aktiv).
#[cfg(windows)]
pub fn difusiones_lan() -> Vec<SocketAddr> {
    use windows::Win32::NetworkManagement::IpHelper::{GetAdaptersInfo, IP_ADAPTER_INFO};

    const MIB_IF_TYPE_ETHERNET: u32 = 6;
    const IF_TYPE_IEEE80211: u32 = 71;
    const NO_ERROR: u32 = 0;

    let mut out: Vec<SocketAddr> = Vec::new();
    unsafe {
        // Größenaufruf → Buffer → tatsächlicher Aufruf (C: MALLOC/OVERFLOW).
        let mut len: u32 = 0;
        // Erster Aufruf liefert die nötige Buffergröße; je nach Windows-
        // Version kommt ERROR_BUFFER_OVERFLOW oder ein anderer Code zurück —
        // entscheidend ist nur, dass len gesetzt wurde.
        GetAdaptersInfo(None, &mut len);
        if len == 0 {
            tracing::error!("DiscoveryManager: GetAdaptersInfo size query failed");
            return out;
        }
        let mut buf = vec![0u8; len as usize];
        let adapters = buf.as_mut_ptr() as *mut IP_ADAPTER_INFO;
        if GetAdaptersInfo(Some(adapters), &mut len) != NO_ERROR {
            tracing::error!("DiscoveryManager: GetAdaptersInfo failed");
            return out;
        }

        let i8_to_str = |arr: &[i8]| -> String {
            arr.iter()
                .take_while(|&&b| b != 0)
                .map(|&b| b as u8)
                .collect::<Vec<u8>>()
                .into_iter()
                .map(|b| b as char)
                .collect()
        };

        let mut p = adapters;
        loop {
            let adapter: &IP_ADAPTER_INFO = &*p;
            // C++: nur Ethernet und WLAN.
            if adapter.Type == IF_TYPE_IEEE80211 || adapter.Type == MIB_IF_TYPE_ETHERNET {
                let ip_str = i8_to_str(&adapter.IpAddressList.IpAddress.String);
                let ip_str: &str = &ip_str;
                let mask_str: String = i8_to_str(&adapter.IpAddressList.IpMask.String);
                let mask_str: &str = &mask_str;
                if !ip_str.is_empty() && ip_str != "0.0.0.0" {
                    if let (Ok(ip), Ok(mask)) = (
                        ip_str.parse::<std::net::Ipv4Addr>(),
                        mask_str.parse::<std::net::Ipv4Addr>(),
                    ) {
                        // broadcast = ip | !mask (C++-Formel)
                        let broadcast = std::net::Ipv4Addr::from(
                            u32::from(ip) | !u32::from(mask),
                        );
                        let sock = SocketAddr::new(IpAddr::V4(broadcast), 0);
                        if !out.contains(&sock) {
                            tracing::debug!(
                                "DiscoveryManager: interface broadcast {broadcast} ({ip_str})"
                            );
                            out.push(sock);
                        }
                    }
                }
            }
            let next = adapter.Next;
            if next.is_null() {
                break;
            }
            p = next;
        }
    }
    out
}

/// Linux: las direcciones de broadcast de cada interfaz real (cable o Wi-Fi) con `getifaddrs`,
/// igual que la rama de Windows. Sin esto, en un PC con varias interfaces (VPN, Docker,
/// libvirt) el broadcast limitado sale solo por la ruta por defecto y la consola no aparece.
#[cfg(unix)]
pub fn difusiones_lan() -> Vec<SocketAddr> {
    let mut candidatas: Vec<InterfazV4> = Vec::new();
    // SAFETY: getifaddrs entrega una lista enlazada que solo se lee y se libera con
    // freeifaddrs; los punteros de cada nodo valen hasta entonces.
    unsafe {
        let mut lista: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut lista) != 0 {
            tracing::error!("DiscoveryManager: getifaddrs failed");
            return Vec::new();
        }
        let v4 = |sa: *const libc::sockaddr| -> Option<std::net::Ipv4Addr> {
            if sa.is_null() {
                return None;
            }
            let sin = &*(sa as *const libc::sockaddr_in);
            Some(std::net::Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr)))
        };
        let mut p = lista;
        while !p.is_null() {
            let ifa = &*p;
            p = ifa.ifa_next;
            if ifa.ifa_addr.is_null() || i32::from((*ifa.ifa_addr).sa_family) != libc::AF_INET {
                continue;
            }
            let nombre = std::ffi::CStr::from_ptr(ifa.ifa_name).to_string_lossy().into_owned();
            let (Some(ip), Some(mascara)) = (v4(ifa.ifa_addr), v4(ifa.ifa_netmask)) else {
                continue;
            };
            let fisica = interfaz_fisica(&nombre);
            candidatas.push(InterfazV4 { nombre, ip, mascara, flags: ifa.ifa_flags, fisica });
        }
        libc::freeifaddrs(lista);
    }
    let out = broadcasts_de(&candidatas);
    for sock in &out {
        tracing::debug!("DiscoveryManager: interface broadcast {}", sock.ip());
    }
    out
}

/// Una dirección IPv4 de una interfaz, tal como la entrega `getifaddrs`.
#[cfg(any(unix, test))]
#[derive(Debug, Clone)]
struct InterfazV4 {
    nombre: String,
    ip: std::net::Ipv4Addr,
    mascara: std::net::Ipv4Addr,
    /// `IFF_*` de `<net/if.h>`.
    flags: u32,
    /// `Some(true)`: tiene hardware detrás (`/sys/class/net/<if>/device`); `None`: no se pudo
    /// saber (sin /sys, por ejemplo en otro Unix).
    fisica: Option<bool>,
}

#[cfg(any(unix, test))]
const IFF_UP: u32 = 0x1;
#[cfg(any(unix, test))]
const IFF_BROADCAST: u32 = 0x2;
#[cfg(any(unix, test))]
const IFF_LOOPBACK: u32 = 0x8;

/// Elige las interfaces por las que vale la pena buscar la consola: activas, con broadcast, que
/// no sean loopback ni virtuales (puentes de Docker o libvirt, veth, túneles de VPN). El
/// broadcast es `ip | !máscara`, la misma fórmula que en Windows.
#[cfg(any(unix, test))]
fn broadcasts_de(interfaces: &[InterfazV4]) -> Vec<SocketAddr> {
    let mut out: Vec<SocketAddr> = Vec::new();
    for i in interfaces {
        if i.flags & IFF_UP == 0 || i.flags & IFF_BROADCAST == 0 || i.flags & IFF_LOOPBACK != 0 {
            continue;
        }
        if i.fisica == Some(false) || i.ip.is_unspecified() {
            continue;
        }
        let mascara = u32::from(i.mascara);
        // /31 y /32 no tienen broadcast.
        if mascara >= 0xFFFF_FFFE {
            continue;
        }
        let broadcast = std::net::Ipv4Addr::from(u32::from(i.ip) | !mascara);
        let sock = SocketAddr::new(IpAddr::V4(broadcast), 0);
        if !out.contains(&sock) {
            tracing::debug!("DiscoveryManager: {} -> {broadcast}", i.nombre);
            out.push(sock);
        }
    }
    out
}

/// En Linux una interfaz con hardware (o virtio en una VM) tiene `/sys/class/net/<if>/device`;
/// los puentes, veth y túneles no. Si /sys no está, no se sabe.
#[cfg(unix)]
fn interfaz_fisica(nombre: &str) -> Option<bool> {
    let base = std::path::Path::new("/sys/class/net");
    if !base.is_dir() {
        return None;
    }
    Some(base.join(nombre).join("device").exists())
}

#[cfg(not(any(windows, unix)))]
pub fn difusiones_lan() -> Vec<SocketAddr> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn interfaz(nombre: &str, ip: [u8; 4], mascara: [u8; 4], flags: u32, fisica: Option<bool>) -> InterfazV4 {
        InterfazV4 { nombre: nombre.into(), ip: ip.into(), mascara: mascara.into(), flags, fisica }
    }

    #[test]
    fn broadcast_solo_de_interfaces_reales() {
        let activa = IFF_UP | IFF_BROADCAST;
        let lista = [
            interfaz("lo", [127, 0, 0, 1], [255, 0, 0, 0], IFF_UP | IFF_LOOPBACK, Some(false)),
            interfaz("enp5s0", [192, 168, 1, 20], [255, 255, 255, 0], activa, Some(true)),
            interfaz("wlan0", [10, 0, 4, 7], [255, 255, 252, 0], activa, Some(true)),
            // Puente de Docker y túnel de VPN: sin hardware detrás.
            interfaz("docker0", [172, 17, 0, 1], [255, 255, 0, 0], activa, Some(false)),
            interfaz("tun0", [10, 8, 0, 2], [255, 255, 255, 0], IFF_UP, Some(false)),
            // Apagada, y una /32 sin broadcast.
            interfaz("enp6s0", [192, 168, 7, 2], [255, 255, 255, 0], IFF_BROADCAST, Some(true)),
            interfaz("wwan0", [100, 64, 1, 1], [255, 255, 255, 255], activa, Some(true)),
            // La misma red por dos interfaces no se repite.
            interfaz("enp7s0", [192, 168, 1, 21], [255, 255, 255, 0], activa, Some(true)),
        ];
        let ips: Vec<String> = broadcasts_de(&lista).iter().map(|s| s.ip().to_string()).collect();
        assert_eq!(ips, ["192.168.1.255", "10.0.7.255"]);
    }

    #[test]
    fn broadcast_sin_sys_acepta_la_interfaz() {
        let lista =
            [interfaz("em0", [192, 168, 50, 9], [255, 255, 255, 0], IFF_UP | IFF_BROADCAST, None)];
        assert_eq!(broadcasts_de(&lista)[0].ip().to_string(), "192.168.50.255");
    }
}
