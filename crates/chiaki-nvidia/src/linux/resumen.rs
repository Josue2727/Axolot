// SPDX-License-Identifier: AGPL-3.0-only
// Extra: Axolot en Linux.
//! Qué GPU usa Axolot en Linux, para Ajustes: la misma estructura que en Windows, sacada de
//! `/sys/class/drm` (ver [`crate::adaptador`]). RTX Video no existe en Linux.

use std::sync::OnceLock;

use crate::adaptador::{self, InfoAdaptador};
use crate::rtx::Soporte;

/// Driver mínimo de RTX Video Super Resolution (solo informativo: en Linux no hay).
pub const DRIVER_VSR: (u32, u32) = (530, 0);
/// Ver [`DRIVER_VSR`].
pub const DRIVER_HDR: (u32, u32) = (545, 0);

/// La GPU en uso y lo que tiene.
#[derive(Debug, Clone, Default)]
pub struct Resumen {
    /// La GPU que usa Axolot (la de alto rendimiento), si hay alguna.
    pub gpu: Option<InfoAdaptador>,
    /// Las demás GPU del PC (p. ej. los gráficos integrados), que Axolot no usa.
    pub otras: Vec<InfoAdaptador>,
    /// RTX Video: en Linux siempre `None`.
    pub rtx: Option<Soporte>,
    /// En Linux siempre `None`.
    pub vsr_actua: Option<bool>,
    /// Extra: la superresolución del driver de Intel (en Linux nunca hay).
    pub intel: Option<Soporte>,
    /// Extra: hasta qué tamaño de video actúa (en Linux nunca hay).
    pub intel_hasta: Option<(u32, u32)>,
}

impl Resumen {
    /// ¿La GPU en uso es NVIDIA?
    pub fn es_nvidia(&self) -> bool {
        self.gpu.as_ref().is_some_and(InfoAdaptador::es_nvidia)
    }

    /// ¿La GPU en uso es AMD?
    pub fn es_amd(&self) -> bool {
        self.gpu.as_ref().is_some_and(InfoAdaptador::es_amd)
    }

    /// ¿Hay RTX Video Super Resolution? (En Linux, no.)
    pub fn rtx_vsr(&self) -> bool {
        self.rtx.is_some_and(|s| s.superresolucion)
    }

    /// ¿Hay RTX Video HDR? (En Linux, no.)
    pub fn rtx_hdr(&self) -> bool {
        self.rtx.is_some_and(|s| s.hdr)
    }

    /// Extra: ¿la GPU en uso es Intel?
    pub fn es_intel(&self) -> bool {
        self.gpu
            .as_ref()
            .is_some_and(|g| g.fabricante == adaptador::INTEL)
    }

    /// Extra: ¿hay superresolución de Intel? (En Linux, no.)
    pub fn intel_vsr(&self) -> bool {
        self.intel.is_some_and(|s| s.superresolucion) && self.intel_hasta.is_some()
    }

    /// Extra: ¿la superresolución de Intel actúa con un video de `video` píxeles? (En Linux, no.)
    pub fn intel_vsr_para(&self, video: (u32, u32)) -> bool {
        self.intel_vsr()
            && self
                .intel_hasta
                .is_some_and(|(w, h)| video.0 <= w && video.1 <= h)
    }
}

/// El resumen de este PC (calculado la primera vez).
pub fn resumen() -> &'static Resumen {
    static R: OnceLock<Resumen> = OnceLock::new();
    R.get_or_init(calcular)
}

fn calcular() -> Resumen {
    let mut todas = adaptador::adaptadores();
    let Some(gpu) = adaptador::preferido() else {
        return Resumen {
            otras: todas,
            ..Default::default()
        };
    };
    todas.retain(|o| o.luid != gpu.luid);
    tracing::info!(
        "GPU in use: {}; others: {:?}",
        gpu.nombre,
        todas.iter().map(|o| o.nombre.as_str()).collect::<Vec<_>>()
    );
    Resumen {
        gpu: Some(gpu),
        otras: todas,
        rtx: None,
        vsr_actua: None,
        intel: None,
        intel_hasta: None,
    }
}
