// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Qué juego corre en la consola: la respuesta SRCH del descubrimiento trae
//! `running-app-name` / `running-app-titleid` (sin PSN).

use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::time::Duration;

use chiaki_core::discovery::{
    packet_fmt, srch_response_parse, DiscoveryCmd, DiscoveryPacket, DISCOVERY_PORT_PS4,
    DISCOVERY_PORT_PS5, DISCOVERY_PROTOCOL_VERSION_PS4, DISCOVERY_PROTOCOL_VERSION_PS5,
};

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
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.set_broadcast(true).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(1500))).ok()?;
    s.send_to(paquete.as_bytes(), ("255.255.255.255", puerto))
        .ok()?;
    let mut buf = [0u8; 1024];
    let (n, de) = s.recv_from(&mut buf).ok()?;
    srch_response_parse(de, &buf[..n]).ok()?;
    Some(de.ip())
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
}
