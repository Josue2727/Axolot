// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: Axolot en Linux.
//! Qué puede hacer este PC, en Linux. Misma API que en Windows, leyendo `/proc` y `/sys`
//! (también se pueden leer dentro de Flatpak):
//!
//! - GPU: `chiaki_nvidia::adaptador` (que lee `/sys/class/drm`).
//! - Decoder: asked to VA-API for the card Axolot uses (see `vaapi.rs`). Where it cannot be
//!   asked (no libva, NVIDIA without a VA-API driver) it stays "not known" and the rules pick
//!   what the processor can take, which is the careful choice.
//! - Memoria: `/proc/meminfo`. Pantalla: el modo preferido de cada salida conectada en
//!   `/sys/class/drm` (sin Hz). Red: la ruta por defecto de `/proc/net/route` y `/sys/class/net`.

use std::path::Path;
use std::sync::OnceLock;
use std::time::Instant;

use crate::{Decodifica, Equipo, Fabricante, Gpu, Pantalla, Red};

#[cfg(not(windows))]
#[path = "vaapi.rs"]
mod vaapi;

/// Tipos de interfaz de IANA (los mismos números que usa Windows).
const IF_TYPE_ETHERNET_CSMACD: u32 = 6;
const IF_TYPE_IEEE80211: u32 = 71;
const IF_TYPE_TUNNEL: u32 = 131;

/// Mira este PC (unos pocos ms: solo lee archivos del sistema).
pub fn detectar() -> Equipo {
    let inicio = Instant::now();
    let rtx = chiaki_nvidia::resumen::resumen();
    let (gpu, decodifica) = gpu_y_decodificador();
    let e = Equipo {
        gpu,
        decodifica,
        hilos: std::thread::available_parallelism().map_or(1, |n| n.get() as u32),
        ram_mib: leer("/proc/meminfo")
            .and_then(|m| mem_total_mib(&m))
            .unwrap_or(0),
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

fn leer(ruta: impl AsRef<Path>) -> Option<String> {
    std::fs::read_to_string(ruta).ok()
}

fn gpu_y_decodificador() -> (Option<Gpu>, Decodifica) {
    static GPU: OnceLock<(Option<Gpu>, Decodifica)> = OnceLock::new();
    GPU.get_or_init(|| {
        let info = chiaki_nvidia::adaptador::preferido();
        // On Linux the "LUID" is the card number (`/sys/class/drm/cardN`).
        #[cfg(not(windows))]
        let decodifica = info
            .as_ref()
            .and_then(|i| vaapi::decodifica(i.luid.0))
            .unwrap_or_default();
        #[cfg(windows)]
        let decodifica = Decodifica::default();
        let gpu = info.map(|info| Gpu {
            fabricante: if info.es_nvidia() {
                Fabricante::Nvidia
            } else if info.es_amd() {
                Fabricante::Amd
            } else if info.fabricante == chiaki_nvidia::adaptador::INTEL {
                Fabricante::Intel
            } else {
                Fabricante::Otro
            },
            nombre: info.nombre,
            vram_mib: info.vram_mib,
        });
        (gpu, decodifica)
    })
    .clone()
}

/// `MemTotal:  32617040 kB` → MiB.
fn mem_total_mib(meminfo: &str) -> Option<u64> {
    let linea = meminfo.lines().find(|l| l.starts_with("MemTotal:"))?;
    let kib: u64 = linea.split_whitespace().nth(1)?.parse().ok()?;
    Some(kib / 1024)
}

/// La salida conectada con más píxeles (su modo preferido, el primero de `modes`).
fn pantalla() -> Option<Pantalla> {
    let salidas = std::fs::read_dir("/sys/class/drm").ok()?;
    salidas
        .flatten()
        .filter(|s| leer(s.path().join("status")).is_some_and(|e| e.trim() == "connected"))
        .filter_map(|s| modo_preferido(&leer(s.path().join("modes"))?))
        .max_by_key(|p| u64::from(p.ancho) * u64::from(p.alto))
}

/// Primera línea de `modes` (`2560x1440`, a veces con sufijo como `1920x1080i`).
fn modo_preferido(modes: &str) -> Option<Pantalla> {
    let (ancho, alto) = modes.lines().next()?.trim().split_once('x')?;
    let alto: String = alto.chars().take_while(char::is_ascii_digit).collect();
    let p = Pantalla {
        ancho: ancho.parse().ok()?,
        alto: alto.parse().ok()?,
        hz: 0,
    };
    (p.ancho > 0 && p.alto > 0).then_some(p)
}

/// Interfaces con ruta por defecto (destino 0.0.0.0, flags UP y GATEWAY) en `/proc/net/route`.
fn interfaces_con_puerta(route: &str) -> Vec<String> {
    let mut v: Vec<String> = route
        .lines()
        .skip(1)
        .filter_map(|l| {
            let c: Vec<&str> = l.split_whitespace().collect();
            let flags = u32::from_str_radix(c.get(3)?, 16).ok()?;
            (c.get(1)? == &"00000000" && flags & 0x3 == 0x3).then(|| c[0].to_string())
        })
        .collect();
    v.dedup();
    v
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
    let Some(route) = leer("/proc/net/route") else {
        return Red::Desconocida;
    };
    let conexiones: Vec<(u32, u64)> = interfaces_con_puerta(&route)
        .iter()
        .map(|nombre| {
            let dir = Path::new("/sys/class/net").join(nombre);
            let tipo = if dir.join("wireless").exists() || dir.join("phy80211").exists() {
                IF_TYPE_IEEE80211
            } else if leer(dir.join("type")).is_some_and(|t| t.trim() == "1") {
                // ARPHRD_ETHER.
                IF_TYPE_ETHERNET_CSMACD
            } else {
                IF_TYPE_TUNNEL
            };
            // Mb/s; -1 o error = no se sabe (el Wi‑Fi no la publica aquí).
            let bps = leer(dir.join("speed"))
                .and_then(|s| s.trim().parse::<u64>().ok())
                .map_or(u64::MAX, |mbps| mbps.saturating_mul(1_000_000));
            (tipo, bps)
        })
        .collect();
    red_de(&conexiones)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memoria_de_meminfo() {
        let m = "MemTotal:       32617040 kB\nMemFree:         1000 kB\n";
        assert_eq!(mem_total_mib(m), Some(31852));
        assert_eq!(mem_total_mib("nada"), None);
    }

    #[test]
    fn modo_de_drm() {
        let p = modo_preferido("2560x1440\n1920x1080\n").unwrap();
        assert_eq!((p.ancho, p.alto, p.hz), (2560, 1440, 0));
        assert_eq!(modo_preferido("1920x1080i\n").map(|p| p.alto), Some(1080));
        assert_eq!(modo_preferido(""), None);
    }

    #[test]
    fn ruta_por_defecto() {
        let r = "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n\
                 enp5s0\t00000000\t0101A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0\n\
                 enp5s0\t0001A8C0\t00000000\t0001\t0\t0\t100\t00FFFFFF\t0\t0\t0\n\
                 wlan0\t00000000\t0101A8C0\t0003\t0\t0\t600\t00000000\t0\t0\t0\n\
                 docker0\t000011AC\t00000000\t0001\t0\t0\t0\t0000FFFF\t0\t0\t0\n";
        assert_eq!(interfaces_con_puerta(r), ["enp5s0", "wlan0"]);
    }

    #[test]
    fn el_cable_gana_al_wifi() {
        let wifi = (IF_TYPE_IEEE80211, u64::MAX);
        let cable = (IF_TYPE_ETHERNET_CSMACD, 1_000_000_000);
        assert_eq!(red_de(&[wifi, cable]), Red::Cable { mbps: 1000 });
        assert_eq!(red_de(&[wifi]), Red::WiFi { mbps: 0 });
        assert_eq!(red_de(&[(IF_TYPE_TUNNEL, 100_000_000)]), Red::Desconocida);
    }
}
