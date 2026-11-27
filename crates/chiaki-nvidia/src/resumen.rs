// SPDX-License-Identifier: AGPL-3.0-only
// Extra: crate nuevo de Axolot.
//! Qué GPU usa Axolot y qué puede hacer, para mostrarlo en Ajustes. Se calcula una vez por
//! proceso (crear un dispositivo de prueba cuesta decenas de ms): la GPU no cambia con la app
//! abierta.

use std::sync::OnceLock;

use windows::core::Interface;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
    D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::Dxgi::IDXGIAdapter;

use crate::adaptador::{self, InfoAdaptador};
use crate::rtx::{self, Soporte};

/// Driver mínimo de RTX Video Super Resolution y de RTX Video HDR (VLC y Chromium usan los
/// mismos cortes).
pub const DRIVER_VSR: (u32, u32) = (530, 0);
/// Ver [`DRIVER_VSR`].
pub const DRIVER_HDR: (u32, u32) = (545, 0);

/// La GPU en uso y lo que tiene.
#[derive(Debug, Clone, Default)]
pub struct Resumen {
    /// La GPU que usa Axolot (la de alto rendimiento), si hay alguna de verdad.
    pub gpu: Option<InfoAdaptador>,
    /// Las demás GPU del PC (p. ej. los gráficos integrados), que Axolot no usa.
    pub otras: Vec<InfoAdaptador>,
    /// Lo que dice el driver de RTX Video (`None` si la GPU no es NVIDIA o no se pudo saber).
    pub rtx: Option<Soporte>,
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

    /// ¿Hay RTX Video Super Resolution?
    pub fn rtx_vsr(&self) -> bool {
        self.rtx.is_some_and(|s| s.superresolucion)
    }

    /// ¿Hay RTX Video HDR?
    pub fn rtx_hdr(&self) -> bool {
        self.rtx.is_some_and(|s| s.hdr)
    }
}

/// El resumen de este PC (calculado la primera vez).
pub fn resumen() -> &'static Resumen {
    static R: OnceLock<Resumen> = OnceLock::new();
    R.get_or_init(calcular)
}

fn calcular() -> Resumen {
    let mut todas = adaptador::adaptadores();
    let Some((raw, gpu)) = adaptador::adaptador_preferido() else {
        return Resumen {
            otras: todas,
            ..Default::default()
        };
    };
    // SAFETY: el puntero trae una referencia para nosotros.
    let a = unsafe { IDXGIAdapter::from_raw(raw) };
    todas.retain(|o| o.luid != gpu.luid);
    let rtx = gpu.es_nvidia().then(|| probar(&a)).flatten();
    tracing::info!(
        "GPU en uso: {} (driver {}); RTX Video: {:?}; otras: {:?}",
        gpu.nombre,
        gpu.driver(),
        rtx,
        todas.iter().map(|o| o.nombre.as_str()).collect::<Vec<_>>()
    );
    Resumen {
        gpu: Some(gpu),
        otras: todas,
        rtx,
    }
}

fn probar(a: &IDXGIAdapter) -> Option<Soporte> {
    let mut d = None;
    // SAFETY: dispositivo de prueba en el adaptador elegido; se suelta al salir.
    unsafe {
        D3D11CreateDevice(
            a,
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut d),
            None,
            None,
        )
        .ok()?;
        rtx::soporte(d?.as_raw()).ok()
    }
}
