// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: crate nuevo de Axolot.
//! Ajustes de stream según el PC de cada persona, de los equipos de 2012 a los de ahora.
//!
//! No hay listas de modelos (serían millones de combinaciones): se mira lo que el PC **puede
//! hacer** ([`detectar`]) y unas reglas puras ([`recomendar`]) eligen resolución, fps, códec y
//! extras:
//!
//! - el decodificador de video de la GPU (D3D11): H.264, HEVC y HEVC de 10 bits, y hasta qué
//!   tamaño;
//! - los hilos del procesador y la memoria (para cuando se decodifica sin la GPU);
//! - la resolución y los Hz de la pantalla más grande;
//! - si va por cable o por Wi‑Fi, y la velocidad del enlace.
//!
//! [`aplicar`] lo escribe en los ajustes: al abrir Axolot solo las claves que nunca se guardaron
//! (no pisa lo que eligió el usuario) y con el botón «Ajustar para este PC», todas.

// Linux: misma API leyendo /proc y /sys (ver el archivo).
#[cfg_attr(not(windows), path = "linux/detectar.rs")]
mod detectar;
// Las funciones puras de la versión de Linux también se prueban en Windows.
#[cfg(all(windows, test))]
#[allow(dead_code)]
#[path = "linux/detectar.rs"]
mod detectar_linux;
mod reglas;

pub use detectar::{detectar, red_de};
pub use reglas::{Actual, CLAVES, Cambio, Limite, Recomendacion, aplicar, faltan, recomendar};

/// Hasta qué altura (líneas: 2160, 1080 o 720) decodifica la GPU cada códec; `None` si no lo
/// decodifica (entonces lo hace el procesador).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Decodifica {
    pub h264: Option<u32>,
    /// HEVC Main (8 bits).
    pub hevc: Option<u32>,
    /// HEVC Main10 (10 bits, el HDR de la PS5).
    pub hevc10: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fabricante {
    Nvidia,
    Amd,
    Intel,
    Otro,
}

/// La GPU que usa Axolot (la de alto rendimiento).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gpu {
    pub nombre: String,
    pub fabricante: Fabricante,
    pub vram_mib: u64,
}

/// La pantalla más grande conectada.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pantalla {
    pub ancho: u32,
    pub alto: u32,
    /// 0 o 1 = la predeterminada del monitor (no se sabe).
    pub hz: u32,
}

/// Cómo sale el PC a la red (la conexión con puerta de enlace).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Red {
    /// Velocidad del enlace en Mb/s (0 = no se sabe).
    Cable {
        mbps: u64,
    },
    WiFi {
        mbps: u64,
    },
    Desconocida,
}

/// Lo que puede hacer este PC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Equipo {
    pub gpu: Option<Gpu>,
    pub decodifica: Decodifica,
    /// Hilos del procesador.
    pub hilos: u32,
    /// Memoria total (0 = no se sabe).
    pub ram_mib: u64,
    pub pantalla: Option<Pantalla>,
    pub red: Red,
    /// RTX Video del driver NVIDIA (superresolución y HDR), según `chiaki_nvidia::resumen`.
    pub rtx_vsr: bool,
    pub rtx_hdr: bool,
    /// Los subtítulos (whisper) correrían en la GPU. Lo pone quien llama (`chiaki-plus`).
    pub whisper_gpu: bool,
}

impl Equipo {
    pub fn es_amd(&self) -> bool {
        self.gpu
            .as_ref()
            .is_some_and(|g| g.fabricante == Fabricante::Amd)
    }
}
