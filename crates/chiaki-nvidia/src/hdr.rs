// SPDX-License-Identifier: AGPL-3.0-only
// Extra: crate nuevo de Axolot.
//! ¿Está en HDR el monitor donde está una ventana?
//!
//! Como dice Microsoft (*Use DirectX with Advanced Color on high/standard dynamic range
//! displays*): se busca la salida DXGI del monitor de la ventana y se mira
//! `DXGI_OUTPUT_DESC1::ColorSpace` (PQ/BT.2020 = HDR), y se vuelve a mirar cuando la fábrica
//! deja de estar al día (`IDXGIFactory1::IsCurrent`), cuando la ventana cambia de monitor o
//! cada tanto (el usuario puede activar el HDR de Windows con la ventana abierta).
//!
//! El nivel de blanco SDR (el control «Brillo del contenido SDR» de Windows) sale de
//! `DisplayConfigGetDeviceInfo(DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL)`; sirve para que
//! lo SDR que se dibuja dentro de una imagen HDR (avisos, menús) tenga el mismo brillo que el
//! resto del escritorio.

use std::time::{Duration, Instant};

use windows::core::Interface;
use windows::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig,
    DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_SDR_WHITE_LEVEL, DISPLAYCONFIG_SOURCE_DEVICE_NAME, QDC_ONLY_ACTIVE_PATHS,
};
use windows::Win32::Foundation::{ERROR_SUCCESS, HWND};
use windows::Win32::Graphics::Dxgi::Common::DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput6};
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, HMONITOR, MONITOR_DEFAULTTONEAREST};

/// Cómo está un monitor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EstadoMonitor {
    /// Windows tiene el HDR activado en este monitor.
    pub hdr: bool,
    /// Brillo máximo que declara el monitor, en nits.
    pub max_nits: f32,
    /// Brillo del blanco SDR que eligió el usuario, en nits (80 si no se sabe).
    pub blanco_sdr_nits: f32,
    /// Bits por color de la salida (8, 10...).
    pub bits: u32,
}

/// Blanco SDR de Windows: el valor viene en milésimas de 80 nits.
pub fn nits_blanco_sdr(valor: u32) -> f32 {
    valor as f32 / 1000.0 * 80.0
}

/// Vigila el monitor de una ventana sin consultar DXGI en cada fotograma.
pub struct Vigia {
    fabrica: Option<IDXGIFactory1>,
    monitor: isize,
    estado: Option<EstadoMonitor>,
    desde: Instant,
}

/// Cada cuánto se vuelve a mirar aunque nada parezca haber cambiado.
const REPASO: Duration = Duration::from_secs(2);

impl Default for Vigia {
    fn default() -> Self {
        Vigia::new()
    }
}

impl Vigia {
    /// Sin consultas hechas todavía.
    pub fn new() -> Vigia {
        Vigia {
            fabrica: None,
            monitor: 0,
            estado: None,
            desde: Instant::now(),
        }
    }

    /// Estado del monitor donde está (la mayor parte de) la ventana `hwnd`.
    pub fn consultar(&mut self, hwnd: isize) -> Option<EstadoMonitor> {
        // SAFETY: MonitorFromWindow acepta cualquier HWND (con uno inválido da el más cercano).
        let mon = unsafe { MonitorFromWindow(HWND(hwnd as *mut _), MONITOR_DEFAULTTONEAREST) };
        // SAFETY: consulta sin efectos sobre una fábrica propia.
        let al_dia = self
            .fabrica
            .as_ref()
            .is_some_and(|f| unsafe { f.IsCurrent() }.as_bool());
        if al_dia && mon.0 as isize == self.monitor && self.desde.elapsed() < REPASO {
            return self.estado;
        }
        if !al_dia {
            // SAFETY: creación estándar de fábrica.
            self.fabrica = unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }.ok();
        }
        self.monitor = mon.0 as isize;
        self.desde = Instant::now();
        self.estado = self.fabrica.as_ref().and_then(|f| estado_de(f, mon));
        self.estado
    }

    /// La próxima consulta vuelve a mirar (p. ej. tras `WM_DISPLAYCHANGE`).
    pub fn olvidar(&mut self) {
        self.fabrica = None;
    }
}

fn estado_de(f: &IDXGIFactory1, mon: HMONITOR) -> Option<EstadoMonitor> {
    // SAFETY: enumeración DXGI estándar con estructuras de salida propias.
    unsafe {
        let mut i = 0;
        while let Ok(a) = f.EnumAdapters1(i) {
            i += 1;
            let mut j = 0;
            while let Ok(o) = a.EnumOutputs(j) {
                j += 1;
                let Ok(d) = o.GetDesc() else { continue };
                if d.Monitor != mon {
                    continue;
                }
                let o6 = o.cast::<IDXGIOutput6>().ok()?;
                let d1 = o6.GetDesc1().ok()?;
                return Some(EstadoMonitor {
                    hdr: d1.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020,
                    max_nits: d1.MaxLuminance,
                    blanco_sdr_nits: blanco_sdr(&d1.DeviceName).unwrap_or(80.0),
                    bits: d1.BitsPerColor,
                });
            }
        }
        None
    }
}

/// Blanco SDR del monitor con nombre GDI `nombre` (`\\.\DISPLAY1`...), en nits.
fn blanco_sdr(nombre: &[u16; 32]) -> Option<f32> {
    // SAFETY: QueryDisplayConfig con búferes del tamaño que pide; estructuras de consulta con
    // su cabecera y tamaño correctos.
    unsafe {
        let (mut np, mut nm) = (0u32, 0u32);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm) != ERROR_SUCCESS {
            return None;
        }
        let mut caminos = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
        let mut modos = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
        if QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut np,
            caminos.as_mut_ptr(),
            &mut nm,
            modos.as_mut_ptr(),
            None,
        ) != ERROR_SUCCESS
        {
            return None;
        }
        caminos.truncate(np as usize);
        for c in &caminos {
            let mut fuente = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size: std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                    adapterId: c.sourceInfo.adapterId,
                    id: c.sourceInfo.id,
                },
                ..Default::default()
            };
            if DisplayConfigGetDeviceInfo(&mut fuente.header) != 0 {
                continue;
            }
            if !mismo_nombre(&fuente.viewGdiDeviceName, nombre) {
                continue;
            }
            let mut blanco = DISPLAYCONFIG_SDR_WHITE_LEVEL {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
                    size: std::mem::size_of::<DISPLAYCONFIG_SDR_WHITE_LEVEL>() as u32,
                    adapterId: c.targetInfo.adapterId,
                    id: c.targetInfo.id,
                },
                ..Default::default()
            };
            if DisplayConfigGetDeviceInfo(&mut blanco.header) != 0 {
                return None;
            }
            return Some(nits_blanco_sdr(blanco.SDRWhiteLevel));
        }
        None
    }
}

fn mismo_nombre(a: &[u16], b: &[u16]) -> bool {
    let corta = |s: &[u16]| -> Vec<u16> { s.iter().copied().take_while(|&c| c != 0).collect() };
    corta(a) == corta(b)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn blanco_sdr_en_nits() {
        // 1000 = 80 nits (el SDR «de referencia»); Windows trae 2500 = 200 nits en HDR.
        assert_eq!(nits_blanco_sdr(1000), 80.0);
        assert_eq!(nits_blanco_sdr(2500), 200.0);
    }

    #[test]
    fn nombres_gdi() {
        let a: Vec<u16> = "\\\\.\\DISPLAY11\0basura".encode_utf16().collect();
        let b: Vec<u16> = "\\\\.\\DISPLAY11\0".encode_utf16().collect();
        let c: Vec<u16> = "\\\\.\\DISPLAY1\0".encode_utf16().collect();
        assert!(mismo_nombre(&a, &b));
        assert!(!mismo_nombre(&a, &c));
    }

    #[test]
    fn consultar_sin_ventana_no_falla() {
        // En CI no hay monitores: tiene que dar None sin entrar en pánico.
        let mut v = Vigia::new();
        let _ = v.consultar(0);
        let _ = v.consultar(0);
    }
}
