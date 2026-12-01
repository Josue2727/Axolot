// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Qué juego corre en la consola: la respuesta SRCH del descubrimiento trae
//! `running-app-name` / `running-app-titleid` (sin PSN).

use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use chiaki_core::discovery::{
    packet_fmt, srch_response_parse, DiscoveryCmd, DiscoveryPacket, DISCOVERY_PORT_PS4,
    DISCOVERY_PORT_PS5, DISCOVERY_PROTOCOL_VERSION_PS4, DISCOVERY_PROTOCOL_VERSION_PS5,
};
pub use chiaki_core::discovery::{DiscoveryHost, DiscoveryHostState};

/// Juego en curso según la consola.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Juego {
    pub titulo: String,
    pub id: Option<String>,
}

/// Pregunta a la consola (unicast) qué está corriendo. `None` si no responde o está en el
/// menú.
pub fn juego_en_curso(ip: IpAddr, ps5: bool) -> Option<Juego> {
    let (puerto, version) = if ps5 {
        (DISCOVERY_PORT_PS5, DISCOVERY_PROTOCOL_VERSION_PS5)
    } else {
        (DISCOVERY_PORT_PS4, DISCOVERY_PROTOCOL_VERSION_PS4)
    };
    let paquete = packet_fmt(&DiscoveryPacket {
        cmd: DiscoveryCmd::Srch,
        protocol_version: Some(version.to_string()),
        user_credential: 0,
    })?;
    let local: SocketAddr = if ip.is_ipv4() {
        "0.0.0.0:0".parse().ok()?
    } else {
        "[::]:0".parse().ok()?
    };
    let s = UdpSocket::bind(local).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(1500))).ok()?;
    s.send_to(paquete.as_bytes(), SocketAddr::new(ip, puerto))
        .ok()?;
    let mut buf = [0u8; 1024];
    let (n, de) = s.recv_from(&mut buf).ok()?;
    let host = srch_response_parse(de, &buf[..n]).ok()?;
    juego_de(host.running_app_name, host.running_app_titleid)
}

/// Busca una consola en la red local (difusión SRCH) y devuelve su IP. Sirve cuando no
/// hay sesión de Remote Play (modo capturadora).
pub fn buscar(ps5: bool) -> Option<IpAddr> {
    let host = buscar_consolas(ps5, Duration::from_millis(1500), true)
        .into_iter()
        .next()?;
    host.host_addr.parse().ok()
}

/// Todas las consolas que responden a la difusión SRCH durante `espera` (con su estado:
/// encendida o en reposo). Con `primera`, vuelve en cuanto responde una.
pub fn buscar_consolas(ps5: bool, espera: Duration, primera: bool) -> Vec<DiscoveryHost> {
    let mut halladas = Vec::new();
    let (puerto, version) = if ps5 {
        (DISCOVERY_PORT_PS5, DISCOVERY_PROTOCOL_VERSION_PS5)
    } else {
        (DISCOVERY_PORT_PS4, DISCOVERY_PROTOCOL_VERSION_PS4)
    };
    let Some(paquete) = packet_fmt(&DiscoveryPacket {
        cmd: DiscoveryCmd::Srch,
        protocol_version: Some(version.to_string()),
        user_credential: 0,
    }) else {
        return halladas;
    };
    let Ok(s) = UdpSocket::bind("0.0.0.0:0") else {
        return halladas;
    };
    if s.set_broadcast(true).is_err() {
        return halladas;
    }
    // Extra: además de 255.255.255.255, a la difusión de cada red real (como la pantalla de
    // inicio): con otro adaptador de la misma prioridad (VirtualBox, VPN) Windows manda la
    // difusión general por ese y la consola no la oye.
    let destinos = std::iter::once(IpAddr::V4(std::net::Ipv4Addr::BROADCAST))
        .chain(crate::red::difusiones_lan().into_iter().map(|a| a.ip()));
    let enviados = destinos
        .filter(|&ip| s.send_to(paquete.as_bytes(), SocketAddr::new(ip, puerto)).is_ok())
        .count();
    if enviados == 0 {
        return halladas;
    }
    let hasta = Instant::now() + espera;
    let mut buf = [0u8; 1024];
    loop {
        let queda = hasta.saturating_duration_since(Instant::now());
        if queda.is_zero() || s.set_read_timeout(Some(queda)).is_err() {
            break;
        }
        let Ok((n, de)) = s.recv_from(&mut buf) else {
            break;
        };
        if let Ok(h) = srch_response_parse(de, &buf[..n]) {
            if !halladas
                .iter()
                .any(|o: &DiscoveryHost| o.host_addr == h.host_addr)
            {
                halladas.push(h);
            }
            if primera {
                break;
            }
        }
    }
    halladas
}

/// `host-id` de la respuesta SRCH para una MAC registrada (12 cifras hex en mayúsculas).
pub fn host_id_de_mac(mac: &[u8; 6]) -> String {
    mac.iter().map(|b| format!("{b:02X}")).collect()
}

/// De las consolas halladas, la que tiene una de estas MAC; si ninguna casa, la primera.
pub fn elegir<'a>(halladas: &'a [DiscoveryHost], macs: &[[u8; 6]]) -> Option<&'a DiscoveryHost> {
    let ids: Vec<String> = macs.iter().map(host_id_de_mac).collect();
    halladas
        .iter()
        .find(|h| {
            h.host_id
                .as_deref()
                .is_some_and(|id| ids.iter().any(|m| m.eq_ignore_ascii_case(id.trim())))
        })
        .or_else(|| halladas.first())
}

/// Normaliza lo que devuelve la consola (vacío = en el menú).
pub fn juego_de(nombre: Option<String>, id: Option<String>) -> Option<Juego> {
    let titulo = nombre
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())?;
    Some(Juego {
        titulo,
        id: id.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normaliza_el_juego() {
        assert_eq!(
            juego_de(
                Some(" Grand Theft Auto VI ".into()),
                Some("PPSA01547".into())
            ),
            Some(Juego {
                titulo: "Grand Theft Auto VI".into(),
                id: Some("PPSA01547".into())
            })
        );
        assert_eq!(juego_de(Some("  ".into()), Some("X".into())), None);
        assert_eq!(juego_de(None, None), None);
        assert_eq!(
            juego_de(Some("Astro".into()), Some("".into())).unwrap().id,
            None
        );
    }

    #[test]
    fn elige_la_consola_registrada() {
        let mac = [0x0a, 0x1b, 0x2c, 0x3d, 0x4e, 0x5f];
        assert_eq!(host_id_de_mac(&mac), "0A1B2C3D4E5F");
        let h = |ip: &str, id: Option<&str>| DiscoveryHost {
            host_addr: ip.into(),
            host_id: id.map(Into::into),
            ..Default::default()
        };
        let halladas = [
            h("10.0.0.2", Some("AAAAAAAAAAAA")),
            h("10.0.0.3", Some("0a1b2c3d4e5f")),
        ];
        assert_eq!(elegir(&halladas, &[mac]).unwrap().host_addr, "10.0.0.3");
        assert_eq!(elegir(&halladas, &[]).unwrap().host_addr, "10.0.0.2");
        assert!(elegir(&[], &[mac]).is_none());
    }
}
