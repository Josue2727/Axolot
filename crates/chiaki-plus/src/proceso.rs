// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Procesos y ventanas de otros programas (OBS).

use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextW, GetWindowThreadProcessId,
};

/// PIDs de los procesos con ese ejecutable (sin distinguir mayúsculas).
pub fn pids(exe: &str) -> Vec<u32> {
    let mut v = Vec::new();
    // SAFETY: instantánea de procesos documentada; la estructura lleva dwSize y el handle
    // se cierra siempre.
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return v;
        };
        let mut e = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let n = e
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(e.szExeFile.len());
            if String::from_utf16_lossy(&e.szExeFile[..n]).eq_ignore_ascii_case(exe) {
                v.push(e.th32ProcessID);
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    v
}

pub fn corriendo(exe: &str) -> bool {
    !pids(exe).is_empty()
}

/// Ventanas de nivel superior (visibles u ocultas) de esos procesos cuyo título empieza
/// por `prefijo`.
pub fn ventanas(pids: &[u32], prefijo: &str) -> Vec<HWND> {
    struct Busqueda<'a> {
        pids: &'a [u32],
        prefijo: &'a str,
        halladas: Vec<HWND>,
    }
    extern "system" fn una(h: HWND, lp: LPARAM) -> BOOL {
        // SAFETY: `lp` apunta a la `Busqueda` viva durante EnumWindows.
        unsafe {
            let b = &mut *(lp.0 as *mut Busqueda);
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if b.pids.contains(&pid) {
                let mut t = [0u16; 160];
                let n = GetWindowTextW(h, &mut t).max(0) as usize;
                if String::from_utf16_lossy(&t[..n]).starts_with(b.prefijo) {
                    b.halladas.push(h);
                }
            }
        }
        true.into()
    }
    if pids.is_empty() {
        return Vec::new();
    }
    let mut b = Busqueda {
        pids,
        prefijo,
        halladas: Vec::new(),
    };
    // SAFETY: la búsqueda vive en esta pila durante toda la enumeración.
    unsafe {
        let _ = EnumWindows(Some(una), LPARAM(&mut b as *mut Busqueda as isize));
    }
    b.halladas
}
