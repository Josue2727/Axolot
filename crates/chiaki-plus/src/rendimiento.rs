// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Ajustes del propio proceso (lo que hacía el «vigía» de PS-WRAP desde fuera):
//! - sin EcoQoS / limitación de energía (Windows no lo manda a núcleos E a baja frecuencia),
//! - preferencia (suave, por CPU sets) por los núcleos de rendimiento en CPUs híbridas,
//! - temporizador del sistema a 1 ms mientras corre.

use windows::Win32::System::SystemInformation::{
    GetSystemCpuSetInformation, SYSTEM_CPU_SET_INFORMATION,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, ProcessPowerThrottling, SetProcessDefaultCpuSets, SetProcessInformation,
    PROCESS_POWER_THROTTLING_STATE,
};

/// CPU set (id, clase de eficiencia) del sistema.
fn cpu_sets() -> Vec<(u32, u8)> {
    // SAFETY: primero se pide el tamaño; luego se recorre el búfer según `Size` de cada
    // entrada, como indica la documentación.
    unsafe {
        let proc = GetCurrentProcess();
        let mut largo = 0u32;
        let _ = GetSystemCpuSetInformation(None, 0, &mut largo, proc, 0);
        if largo == 0 {
            return Vec::new();
        }
        let mut buf = vec![0u8; largo as usize];
        if !GetSystemCpuSetInformation(
            Some(buf.as_mut_ptr().cast::<SYSTEM_CPU_SET_INFORMATION>()),
            largo,
            &mut largo,
            proc,
            0,
        )
        .as_bool()
        {
            return Vec::new();
        }
        let mut v = Vec::new();
        let mut i = 0usize;
        while i + std::mem::size_of::<SYSTEM_CPU_SET_INFORMATION>() <= largo as usize {
            let e = &*buf.as_ptr().add(i).cast::<SYSTEM_CPU_SET_INFORMATION>();
            if e.Size == 0 {
                break;
            }
            let c = e.Anonymous.CpuSet;
            v.push((c.Id, c.EfficiencyClass));
            i += e.Size as usize;
        }
        v
    }
}

/// Ids de los núcleos de máxima clase de eficiencia (núcleos P). Vacío si la CPU no es
/// híbrida (entonces no conviene restringir nada).
pub fn nucleos_rendimiento(sets: &[(u32, u8)]) -> Vec<u32> {
    let (Some(max), Some(min)) = (
        sets.iter().map(|s| s.1).max(),
        sets.iter().map(|s| s.1).min(),
    ) else {
        return Vec::new();
    };
    if max == min {
        return Vec::new();
    }
    sets.iter().filter(|s| s.1 == max).map(|s| s.0).collect()
}

/// Aplica los ajustes al proceso actual. Devuelve un resumen para el log.
pub fn aplicar() -> String {
    let mut hecho = Vec::new();
    // SAFETY: llamadas sobre el pseudo-handle del propio proceso con estructuras completas.
    unsafe {
        let proc = GetCurrentProcess();
        // ControlMask = EXECUTION_SPEED (1) | IGNORE_TIMER_RESOLUTION (4), StateMask = 0:
        // «nunca limitar».
        let estado = PROCESS_POWER_THROTTLING_STATE {
            Version: 1,
            ControlMask: 1 | 4,
            StateMask: 0,
        };
        if SetProcessInformation(
            proc,
            ProcessPowerThrottling,
            (&estado as *const PROCESS_POWER_THROTTLING_STATE).cast(),
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
        .is_ok()
        {
            hecho.push("sin EcoQoS".to_owned());
        }
        let p = nucleos_rendimiento(&cpu_sets());
        if !p.is_empty() && SetProcessDefaultCpuSets(proc, Some(&p)).as_bool() {
            hecho.push(format!("{} núcleos P preferidos", p.len()));
        }
        if windows::Win32::Media::timeBeginPeriod(1) == 0 {
            hecho.push("temporizador 1 ms".to_owned());
        }
    }
    hecho.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elige_los_nucleos_p() {
        // 265K: 8 P (clase 1) + 12 E (clase 0).
        let sets: Vec<(u32, u8)> = (0..20).map(|i| (256 + i, u8::from(i < 8))).collect();
        assert_eq!(nucleos_rendimiento(&sets), (256..264).collect::<Vec<_>>());
        // CPU no híbrida: no se restringe.
        assert!(nucleos_rendimiento(&[(1, 0), (2, 0)]).is_empty());
        assert!(nucleos_rendimiento(&[]).is_empty());
    }

    #[test]
    fn lee_los_cpu_sets_del_equipo() {
        assert!(!cpu_sets().is_empty());
    }
}
