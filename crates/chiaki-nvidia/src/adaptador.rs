// SPDX-License-Identifier: AGPL-3.0-only
// Extra: crate nuevo de Axolot.
//! Qué GPU usar y qué es cada una.
//!
//! `D3D11CreateDevice(None, …)` usa el adaptador 0, que es el que Windows pone primero: casi
//! siempre la GPU del monitor principal, pero en un PC con gráficos integrados y una dedicada
//! puede ser la integrada (por ejemplo si en *Configuración → Pantalla → Gráficos* la app quedó
//! en «Ahorro de energía»). Entonces el video, AMF y RTX Video caerían en la GPU equivocada.
//! [`preferido`] elige la de **alto rendimiento** a propósito
//! (`IDXGIFactory6::EnumAdapterByGpuPreference`), sin contar el adaptador por software.
//!
//! Para pruebas se puede forzar con la variable `AXOLOT_GPU` (`nvidia`, `amd`, `intel` o parte
//! del nombre).

#[cfg(windows)]
use core::ffi::c_void;

#[cfg(windows)]
use windows::core::Interface;
#[cfg(windows)]
use windows::Win32::Graphics::Direct3D11::ID3D11Device;
#[cfg(windows)]
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIDevice, IDXGIFactory1, IDXGIFactory6,
    DXGI_ADAPTER_DESC1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
};

/// Id PCI de NVIDIA.
pub const NVIDIA: u32 = 0x10DE;
/// Id PCI de AMD.
pub const AMD: u32 = 0x1002;
/// Id PCI de Intel.
pub const INTEL: u32 = 0x8086;
/// Id de Microsoft (WARP, pantalla básica, video de Hyper-V).
#[cfg(windows)]
const MICROSOFT: u32 = 0x1414;

/// Una GPU tal como la ve DXGI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoAdaptador {
    /// Nombre del driver, p. ej. «NVIDIA GeForce RTX 5070 Ti».
    pub nombre: String,
    /// Id PCI del fabricante ([`NVIDIA`], [`AMD`], [`INTEL`]...).
    pub fabricante: u32,
    /// LUID del adaptador (parte baja, parte alta): lo identifica mientras Windows esté encendido.
    pub luid: (u32, i32),
    /// Memoria de video dedicada en MiB (en una integrada es lo poco que reserva la BIOS).
    pub vram_mib: u64,
    /// Versión del driver de modo usuario, `a.b.c.d` (p. ej. `32.0.16.2140`).
    pub umd: [u16; 4],
}

impl InfoAdaptador {
    /// ¿Es una NVIDIA?
    pub fn es_nvidia(&self) -> bool {
        self.fabricante == NVIDIA
    }

    /// ¿Es una AMD (Radeon)?
    pub fn es_amd(&self) -> bool {
        self.fabricante == AMD
    }

    /// Versión del driver NVIDIA como la llama NVIDIA (`32.0.16.2140` → `(621, 40)`).
    pub fn driver_nvidia(&self) -> Option<(u32, u32)> {
        self.es_nvidia().then(|| version_nvidia(self.umd))
    }

    /// Versión del driver para mostrar: «621.40» en NVIDIA, la de Windows en las demás.
    pub fn driver(&self) -> String {
        match self.driver_nvidia() {
            Some((a, b)) => format!("{a}.{b:02}"),
            None => format!(
                "{}.{}.{}.{}",
                self.umd[0], self.umd[1], self.umd[2], self.umd[3]
            ),
        }
    }

    #[cfg(windows)]
    fn desde(d: &DXGI_ADAPTER_DESC1, umd: i64) -> InfoAdaptador {
        let n = d
            .Description
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(d.Description.len());
        let u = umd as u64;
        InfoAdaptador {
            nombre: String::from_utf16_lossy(&d.Description[..n])
                .trim()
                .to_owned(),
            fabricante: d.VendorId,
            luid: (d.AdapterLuid.LowPart, d.AdapterLuid.HighPart),
            vram_mib: d.DedicatedVideoMemory as u64 / (1 << 20),
            umd: [
                (u >> 48) as u16,
                (u >> 32) as u16,
                (u >> 16) as u16,
                u as u16,
            ],
        }
    }
}

/// El número de driver de NVIDIA sale de las dos últimas partes de la versión de Windows:
/// `32.0.16.2140` → últimas cinco cifras de `16` y `2140` → `62140` → 621.40.
pub fn version_nvidia(umd: [u16; 4]) -> (u32, u32) {
    let v = (u32::from(umd[2]) % 10) * 10_000 + u32::from(umd[3]);
    (v / 100, v % 100)
}

/// Índice que hay que usar de `lista` (en orden de alto rendimiento), según `forzar`
/// (`AXOLOT_GPU`): un fabricante o parte del nombre. Sin `forzar`, la primera.
pub fn elegir(lista: &[InfoAdaptador], forzar: Option<&str>) -> Option<usize> {
    if lista.is_empty() {
        return None;
    }
    let Some(f) = forzar.map(str::trim).filter(|f| !f.is_empty()) else {
        return Some(0);
    };
    let f = f.to_lowercase();
    let fabricante = match f.as_str() {
        "nvidia" => Some(NVIDIA),
        "amd" | "radeon" => Some(AMD),
        "intel" => Some(INTEL),
        _ => None,
    };
    lista
        .iter()
        .position(|a| {
            fabricante.map_or_else(
                || a.nombre.to_lowercase().contains(&f),
                |v| a.fabricante == v,
            )
        })
        .or(Some(0))
}

/// Las GPU de verdad (sin el adaptador por software), de más a menos rendimiento.
pub fn adaptadores() -> Vec<InfoAdaptador> {
    lista().into_iter().map(|(_, i)| i).collect()
}

#[cfg(windows)]
fn lista() -> Vec<(IDXGIAdapter1, InfoAdaptador)> {
    let mut v = Vec::new();
    // SAFETY: llamadas DXGI estándar; las descripciones se leen dentro de su tamaño.
    unsafe {
        let Ok(f) = CreateDXGIFactory1::<IDXGIFactory1>() else {
            return v;
        };
        let f6 = f.cast::<IDXGIFactory6>().ok();
        let mut i = 0;
        loop {
            let a: windows::core::Result<IDXGIAdapter1> = match &f6 {
                Some(f6) => f6.EnumAdapterByGpuPreference(i, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE),
                None => f.EnumAdapters1(i),
            };
            let Ok(a) = a else { break };
            i += 1;
            let Ok(d) = a.GetDesc1() else { continue };
            // WARP y los adaptadores de Microsoft (pantalla básica, Hyper-V) no son GPU.
            if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 || d.VendorId == MICROSOFT {
                continue;
            }
            let umd = a.CheckInterfaceSupport(&IDXGIDevice::IID).unwrap_or(0);
            let info = InfoAdaptador::desde(&d, umd);
            v.push((a, info));
        }
    }
    v
}

/// La GPU que debe usar Axolot: la de alto rendimiento (o la de `AXOLOT_GPU`).
pub fn preferido() -> Option<InfoAdaptador> {
    let l = lista();
    let forzar = std::env::var("AXOLOT_GPU").ok();
    elegir(
        &l.iter().map(|(_, i)| i.clone()).collect::<Vec<_>>(),
        forzar.as_deref(),
    )
    .map(|i| l[i].1.clone())
}

/// Como [`preferido`], con el `IDXGIAdapter1` para pasarlo a `D3D11CreateDevice` (entonces el
/// tipo de driver debe ser `D3D_DRIVER_TYPE_UNKNOWN`).
///
/// El puntero lleva **una referencia para quien llama**: hay que soltarla (por ejemplo
/// adoptándolo con `IDXGIAdapter::from_raw`). `None` si no hay GPU de verdad (p. ej. en CI);
/// entonces se usa el adaptador predeterminado como antes.
#[cfg(windows)]
pub fn adaptador_preferido() -> Option<(*mut c_void, InfoAdaptador)> {
    let mut l = lista();
    let forzar = std::env::var("AXOLOT_GPU").ok();
    let i = elegir(
        &l.iter().map(|(_, i)| i.clone()).collect::<Vec<_>>(),
        forzar.as_deref(),
    )?;
    let (a, info) = l.swap_remove(i);
    Some((a.into_raw(), info))
}

/// La GPU de un `ID3D11Device` ya creado.
///
/// # Safety
/// `device` debe ser un `ID3D11Device` vivo (o nulo).
#[cfg(windows)]
pub unsafe fn de_dispositivo(device: *mut c_void) -> Option<InfoAdaptador> {
    // SAFETY: lo garantiza quien llama; solo se toma prestado.
    let dev = unsafe { ID3D11Device::from_raw_borrowed(&device) }?;
    // SAFETY: consultas DXGI sobre un dispositivo vivo.
    unsafe {
        let a = dev.cast::<IDXGIDevice>().ok()?.GetAdapter().ok()?;
        let a1 = a.cast::<IDXGIAdapter1>().ok()?;
        let d = a1.GetDesc1().ok()?;
        let umd = a1.CheckInterfaceSupport(&IDXGIDevice::IID).unwrap_or(0);
        Some(InfoAdaptador::desde(&d, umd))
    }
}

/// Linux: las GPU de `/sys/class/drm/cardN/device` (fabricante, modelo y, con amdgpu, la VRAM).
/// No hay LUID: se usa el número de la tarjeta. Tampoco se lee la versión del driver (`umd`
/// queda en cero). Orden: primero las que no son Intel y, entre ellas, la de más VRAM (la
/// dedicada antes que la integrada).
#[cfg(not(windows))]
fn lista() -> Vec<((), InfoAdaptador)> {
    let Ok(dir) = std::fs::read_dir("/sys/class/drm") else {
        return Vec::new();
    };
    let mut v: Vec<InfoAdaptador> = dir
        .flatten()
        .filter_map(|e| {
            let nombre = e.file_name().to_string_lossy().into_owned();
            // `card0` sí; `card0-DP-1` (una salida de video) y `renderD128` no.
            let indice: u32 = nombre.strip_prefix("card")?.parse().ok()?;
            let dev = e.path().join("device");
            let leer = |f: &str| std::fs::read_to_string(dev.join(f)).ok();
            info_de_sysfs(
                indice,
                &leer("vendor")?,
                &leer("device")?,
                leer("mem_info_vram_total").as_deref(),
            )
        })
        .collect();
    v.sort_by_key(|a| std::cmp::Reverse((a.fabricante != INTEL, a.vram_mib)));
    v.into_iter().map(|a| ((), a)).collect()
}

/// Una GPU a partir de los archivos de sysfs (`0x1002`, `0x7590`, VRAM en bytes).
#[cfg(any(not(windows), test))]
fn info_de_sysfs(
    indice: u32,
    vendor: &str,
    device: &str,
    vram_bytes: Option<&str>,
) -> Option<InfoAdaptador> {
    let hex = |s: &str| u32::from_str_radix(s.trim().trim_start_matches("0x"), 16).ok();
    let fabricante = hex(vendor)?;
    let modelo = hex(device)?;
    let marca = match fabricante {
        NVIDIA => "NVIDIA",
        AMD => "AMD",
        INTEL => "Intel",
        _ => "GPU",
    };
    Some(InfoAdaptador {
        nombre: format!("{marca} {fabricante:04x}:{modelo:04x}"),
        fabricante,
        luid: (indice, 0),
        vram_mib: vram_bytes
            .and_then(|b| b.trim().parse::<u64>().ok())
            .map_or(0, |b| b / (1 << 20)),
        umd: [0; 4],
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn gpu(nombre: &str, fabricante: u32) -> InfoAdaptador {
        InfoAdaptador {
            nombre: nombre.into(),
            fabricante,
            luid: (1, 0),
            vram_mib: 0,
            umd: [32, 0, 16, 2140],
        }
    }

    #[test]
    fn version_del_driver_nvidia() {
        assert_eq!(version_nvidia([32, 0, 16, 2140]), (621, 40));
        assert_eq!(version_nvidia([32, 0, 15, 6094]), (560, 94));
        assert_eq!(version_nvidia([31, 0, 15, 3099]), (530, 99));
        let g = gpu("NVIDIA GeForce RTX 5070 Ti", NVIDIA);
        assert_eq!(g.driver(), "621.40");
        let mut a = gpu("AMD Radeon(TM) Graphics", AMD);
        a.umd = [32, 0, 21042, 62];
        assert_eq!(a.driver_nvidia(), None);
        assert_eq!(a.driver(), "32.0.21042.62");
        a.umd = [32, 0, 16, 5];
        a.fabricante = NVIDIA;
        assert_eq!(a.driver(), "600.05");
    }

    #[test]
    fn elige_la_primera_salvo_que_se_fuerce() {
        // Orden de alto rendimiento: la dedicada primero, la integrada después.
        let l = [
            gpu("NVIDIA GeForce RTX 5070 Ti", NVIDIA),
            gpu("AMD Radeon(TM) Graphics", AMD),
        ];
        assert_eq!(elegir(&l, None), Some(0));
        assert_eq!(elegir(&l, Some("")), Some(0));
        assert_eq!(elegir(&l, Some("amd")), Some(1));
        assert_eq!(elegir(&l, Some("Radeon")), Some(1));
        assert_eq!(elegir(&l, Some("rtx 5070")), Some(0));
        // Lo forzado no existe: la de alto rendimiento.
        assert_eq!(elegir(&l, Some("intel")), Some(0));
        assert_eq!(elegir(&[], None), None);
    }

    #[test]
    fn gpu_de_linux_desde_sysfs() {
        let a = info_de_sysfs(1, "0x1002\n", "0x7590\n", Some("17163091968\n")).unwrap();
        assert!(a.es_amd());
        assert_eq!(a.nombre, "AMD 1002:7590");
        assert_eq!(a.vram_mib, 16368);
        assert_eq!(a.luid, (1, 0));
        let n = info_de_sysfs(0, "0x10de", "0x2c05", None).unwrap();
        assert!(n.es_nvidia());
        assert_eq!(n.vram_mib, 0);
        assert_eq!(info_de_sysfs(0, "basura", "0x1", None), None);
    }

    #[cfg(windows)]
    #[test]
    fn nunca_el_adaptador_por_software() {
        // En CI solo está WARP: la lista queda vacía y se usa el predeterminado.
        for a in adaptadores() {
            assert_ne!(a.fabricante, MICROSOFT, "{a:?}");
        }
    }
}
