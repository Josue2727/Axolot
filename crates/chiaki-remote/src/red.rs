//! Extra de Axolot: prueba de la red para jugar fuera de casa (Ajustes › Stream).
//!
//! Mide, desde esta PC, lo que decide si el hole punching de PSN puede pasar:
//! - cómo asigna puertos el NAT: el mismo socket le pregunta a varios servidores STUN y se
//!   comparan los puertos públicos que ven;
//! - si el router responde a UPnP;
//! - si hay otro NAT detrás del router (CGNAT del proveedor o doble NAT).
//!
//! No guarda, no registra y no devuelve ninguna IP: solo el resultado.

use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::time::Duration;

use crate::holepunch::upnp;
use crate::stun::{self, StunServer};

/// Cómo asigna puertos el NAT de esta red.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nat {
    /// La PC tiene la IP pública (sin NAT).
    SinNat,
    /// El mismo puerto público para todos los destinos: el hole punching pasa.
    Abierto,
    /// Un puerto distinto por destino, pero con un salto fijo: suele pasar adivinando puertos.
    Predecible,
    /// Puertos sin patrón o varias IP públicas: el hole punching casi nunca pasa.
    Estricto,
    /// Solo respondió un servidor: no se puede saber.
    Desconocido,
    /// Ningún servidor STUN respondió: UDP bloqueado o sin internet.
    SinRespuesta,
}

/// Si hay otro NAT entre el router e internet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OtroNat {
    No,
    /// La IP «pública» del router es privada o de CGNAT, o no es la que ve internet.
    Si,
    /// Sin UPnP no se puede saber.
    Desconocido,
}

/// El resultado de [`probar`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Diagnostico {
    pub nat: Nat,
    /// El router respondió a UPnP (dio su IP externa).
    pub upnp: bool,
    pub otro_nat: OtroNat,
}

/// En una palabra: ¿se va a poder jugar fuera de casa con esta red?
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Veredicto {
    Bien,
    Regular,
    Mal,
}

/// Qué hacer, según el resultado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Consejo {
    /// Ningún servidor respondió: revisar la conexión o probar otra red.
    SinInternet,
    /// Activar «Adivinar puertos» (está apagado y el NAT es predecible o no se sabe).
    AdivinarPuertos,
    /// Activar UPnP en el router.
    ActivarUpnp,
    /// El proveedor comparte la IP (CGNAT) o hay dos routers: pedir IP pública o quitar uno.
    Cgnat,
    /// Plan B: una VPN de malla (Tailscale, ZeroTier, WireGuard) y la IP de la consola a mano.
    VpnDeMalla,
}

impl Diagnostico {
    pub fn veredicto(&self) -> Veredicto {
        match self.nat {
            Nat::SinNat | Nat::Abierto => Veredicto::Bien,
            Nat::Predecible | Nat::Desconocido => Veredicto::Regular,
            Nat::Estricto | Nat::SinRespuesta => Veredicto::Mal,
        }
    }

    /// Los consejos, del más útil al menos. `adivinar_puertos`: cómo está ese ajuste ahora.
    pub fn consejos(&self, adivinar_puertos: bool) -> Vec<Consejo> {
        let mut c = Vec::new();
        match self.nat {
            Nat::SinNat | Nat::Abierto => {}
            Nat::SinRespuesta => {
                c.push(Consejo::SinInternet);
                c.push(Consejo::VpnDeMalla);
            }
            Nat::Predecible | Nat::Desconocido => {
                if !adivinar_puertos {
                    c.push(Consejo::AdivinarPuertos);
                }
                if !self.upnp {
                    c.push(Consejo::ActivarUpnp);
                }
                if self.otro_nat == OtroNat::Si {
                    c.push(Consejo::Cgnat);
                }
            }
            Nat::Estricto => {
                if !self.upnp {
                    c.push(Consejo::ActivarUpnp);
                }
                if self.otro_nat == OtroNat::Si {
                    c.push(Consejo::Cgnat);
                }
                c.push(Consejo::VpnDeMalla);
            }
        }
        c
    }
}

/// Clasifica las respuestas de STUN (IP y puerto públicos que vio cada servidor, en orden,
/// todas del mismo socket). `local`: la IP de esta PC en su red.
pub fn clasificar(respuestas: &[(IpAddr, u16)], local: Option<IpAddr>) -> Nat {
    let Some(&(ip0, _)) = respuestas.first() else {
        return Nat::SinRespuesta;
    };
    if local.is_some_and(|l| respuestas.iter().any(|(ip, _)| *ip == l)) {
        return Nat::SinNat;
    }
    if respuestas.len() < 2 {
        return Nat::Desconocido;
    }
    // Varias IP públicas para el mismo socket: NAT con un grupo de IP (típico de CGNAT grande).
    if respuestas.iter().any(|(ip, _)| *ip != ip0) {
        return Nat::Estricto;
    }
    let saltos: Vec<i32> = respuestas
        .windows(2)
        .map(|w| i32::from(w[1].1) - i32::from(w[0].1))
        .collect();
    if saltos.iter().all(|s| *s == 0) {
        return Nat::Abierto;
    }
    // Salto fijo y chico: adivinar puertos lo alcanza. Con solo dos respuestas no se ve el
    // patrón: se acepta si el salto es muy chico.
    let fijo = saltos.iter().all(|s| *s == saltos[0]);
    let limite = if saltos.len() >= 2 { 64 } else { 8 };
    if fijo && saltos[0].abs() <= limite {
        Nat::Predecible
    } else {
        Nat::Estricto
    }
}

/// IP privada (RFC 1918) o de CGNAT (100.64.0.0/10): no es una IP pública de verdad.
pub fn es_ip_compartida(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    ip.is_private() || ip.is_link_local() || (a == 100 && (64..128).contains(&b))
}

/// ¿Hay otro NAT detrás del router? `router`: la IP externa que dice el router por UPnP;
/// `internet`: la que vio STUN.
pub fn otro_nat(router: Option<IpAddr>, internet: Option<IpAddr>) -> OtroNat {
    match router {
        None => OtroNat::Desconocido,
        Some(IpAddr::V4(r)) if es_ip_compartida(r) => OtroNat::Si,
        Some(r) => match internet {
            Some(i) if i != r => OtroNat::Si,
            _ => OtroNat::No,
        },
    }
}

/// Los servidores, uno por host (con dos puertos del mismo host, un NAT que depende solo de la
/// IP de destino parecería abierto).
fn servidores() -> Vec<StunServer> {
    [
        ("stun.moonlight-stream.org", 3478),
        ("stun.l.google.com", 19302),
        ("stun1.l.google.com", 19302),
        ("stun2.l.google.com", 19302),
        ("stun3.l.google.com", 19302),
        ("stun4.l.google.com", 19302),
    ]
    .iter()
    .map(|(h, p)| StunServer::new(h, *p))
    .collect()
}

/// Hasta 4 respuestas de STUN con un solo socket. Si los dos primeros no responden, se deja
/// de probar (sin UDP hacia afuera, cada uno esperaría 5 s más).
fn preguntar_stun() -> Vec<(IpAddr, u16)> {
    let mut sock = UdpSocket::bind("0.0.0.0:0").ok();
    let mut respuestas = Vec::new();
    let mut fallos = 0;
    for s in servidores() {
        if respuestas.len() >= 4 || sock.is_none() || (respuestas.is_empty() && fallos >= 2) {
            break;
        }
        let (mut ip, mut puerto) = (String::new(), 0u16);
        if stun::stun_get_external_address_from_server(&s, &mut ip, &mut puerto, &mut sock, true) {
            if let Ok(ip) = ip.parse::<IpAddr>() {
                respuestas.push((ip, puerto));
                continue;
            }
        }
        fallos += 1;
    }
    respuestas
}

/// La IP externa que dice el router por UPnP, si responde.
fn preguntar_upnp() -> Option<IpAddr> {
    let gw = upnp::discover(Duration::from_secs(2)).ok()?;
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(3))
        .build();
    upnp::get_external_address(&agent, &gw).ok()?.trim().parse().ok()
}

fn ip_local() -> Option<IpAddr> {
    let mut s = String::new();
    upnp::get_client_addr_local(&mut s).ok()?;
    s.parse().ok()
}

/// Hace la prueba (bloquea: unos segundos; hasta ~15 s si UDP está bloqueado). Hay que
/// llamarla fuera del hilo de la interfaz.
pub fn probar() -> Diagnostico {
    let (stun, router) = std::thread::scope(|s| {
        let router = s.spawn(preguntar_upnp);
        let stun = preguntar_stun();
        (stun, router.join().ok().flatten())
    });
    let d = Diagnostico {
        nat: clasificar(&stun, ip_local()),
        upnp: router.is_some(),
        otro_nat: otro_nat(router, stun.first().map(|(ip, _)| *ip)),
    };
    tracing::info!(
        "network test: NAT {:?}, UPnP {}, other NAT {:?}, {} STUN answers",
        d.nat,
        d.upnp,
        d.otro_nat,
        stun.len()
    );
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn clasifica_el_nat() {
        let p = |puertos: &[u16]| -> Vec<(IpAddr, u16)> {
            puertos.iter().map(|x| (ip("203.0.113.7"), *x)).collect()
        };
        let local = Some(ip("192.168.1.31"));
        assert_eq!(clasificar(&[], local), Nat::SinRespuesta);
        assert_eq!(clasificar(&p(&[5000]), local), Nat::Desconocido);
        assert_eq!(clasificar(&p(&[5000, 5000, 5000, 5000]), local), Nat::Abierto);
        assert_eq!(clasificar(&p(&[5000, 5000]), local), Nat::Abierto);
        assert_eq!(clasificar(&p(&[5000, 5001, 5002, 5003]), local), Nat::Predecible);
        assert_eq!(clasificar(&p(&[5000, 5004, 5008]), local), Nat::Predecible);
        assert_eq!(clasificar(&p(&[5000, 5002]), local), Nat::Predecible);
        assert_eq!(clasificar(&p(&[5000, 5100]), local), Nat::Estricto);
        assert_eq!(clasificar(&p(&[5000, 41234, 2210, 60001]), local), Nat::Estricto);
        assert_eq!(clasificar(&p(&[5000, 5001, 5007]), local), Nat::Estricto);
        // Dos IP públicas para el mismo socket.
        let dos = [(ip("203.0.113.7"), 5000), (ip("203.0.113.8"), 5000)];
        assert_eq!(clasificar(&dos, local), Nat::Estricto);
        // La PC tiene la IP pública.
        let directa = [(ip("203.0.113.7"), 5000), (ip("203.0.113.7"), 5000)];
        assert_eq!(clasificar(&directa, Some(ip("203.0.113.7"))), Nat::SinNat);
    }

    #[test]
    fn detecta_cgnat_y_doble_nat() {
        assert!(es_ip_compartida("100.64.0.1".parse().unwrap()));
        assert!(es_ip_compartida("100.127.255.254".parse().unwrap()));
        assert!(!es_ip_compartida("100.128.0.1".parse().unwrap()));
        assert!(es_ip_compartida("10.0.0.2".parse().unwrap()));
        assert!(es_ip_compartida("192.168.0.2".parse().unwrap()));
        assert!(!es_ip_compartida("203.0.113.7".parse().unwrap()));
        assert_eq!(otro_nat(None, Some(ip("203.0.113.7"))), OtroNat::Desconocido);
        assert_eq!(otro_nat(Some(ip("100.70.1.2")), None), OtroNat::Si);
        assert_eq!(otro_nat(Some(ip("192.168.0.2")), Some(ip("203.0.113.7"))), OtroNat::Si);
        assert_eq!(otro_nat(Some(ip("203.0.113.9")), Some(ip("203.0.113.7"))), OtroNat::Si);
        assert_eq!(otro_nat(Some(ip("203.0.113.7")), Some(ip("203.0.113.7"))), OtroNat::No);
        assert_eq!(otro_nat(Some(ip("203.0.113.7")), None), OtroNat::No);
    }

    #[test]
    fn veredicto_y_consejos() {
        let d = |nat, upnp, otro_nat| Diagnostico { nat, upnp, otro_nat };
        let bien = d(Nat::Abierto, false, OtroNat::Si);
        assert_eq!(bien.veredicto(), Veredicto::Bien);
        assert!(bien.consejos(false).is_empty(), "con el NAT abierto no hace falta nada");

        let pred = d(Nat::Predecible, false, OtroNat::Desconocido);
        assert_eq!(pred.veredicto(), Veredicto::Regular);
        assert_eq!(pred.consejos(false), vec![Consejo::AdivinarPuertos, Consejo::ActivarUpnp]);
        assert_eq!(pred.consejos(true), vec![Consejo::ActivarUpnp]);

        let estricto = d(Nat::Estricto, true, OtroNat::Si);
        assert_eq!(estricto.veredicto(), Veredicto::Mal);
        assert_eq!(estricto.consejos(true), vec![Consejo::Cgnat, Consejo::VpnDeMalla]);

        let nada = d(Nat::SinRespuesta, false, OtroNat::Desconocido);
        assert_eq!(nada.veredicto(), Veredicto::Mal);
        assert_eq!(nada.consejos(false), vec![Consejo::SinInternet, Consejo::VpnDeMalla]);
    }

    /// Con la red de verdad (STUN a Moonlight/Google y UPnP en la red local). A mano:
    /// `cargo test -p chiaki-remote red::tests::prueba_real -- --ignored --nocapture`.
    #[test]
    #[ignore = "usa la red de verdad"]
    fn prueba_real() {
        let d = probar();
        println!("{d:?} → {:?}, consejos {:?}", d.veredicto(), d.consejos(false));
    }
}
