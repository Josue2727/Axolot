// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: Axolot en Linux.
//! Procesos de otros programas (OBS), en Linux: `/proc/<pid>/comm`. Los nombres de Windows que
//! usa el código común (`obs64.exe`) se traducen al del proceso de Linux (`obs`).

/// Lanza este mismo exe con `args` en un proceso aparte, con prioridad baja y en su propio
/// grupo de procesos (sigue aunque se cierre Axolot).
pub fn aparte(args: &[std::ffi::OsString]) -> Result<std::process::Child, String> {
    use crate::linux::CommandExt as _;
    use std::process::{Command, Stdio};
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // Las mismas banderas que en Windows; `linux::CommandExt` las traduce.
    Command::new(&exe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000 | 0x0000_4000 | 0x0100_0000)
        .spawn()
        .map_err(|e| e.to_string())
}

/// Nombre del proceso en Linux (`comm`, como mucho 15 bytes) para un ejecutable de Windows.
fn nombre_linux(exe: &str) -> String {
    let base = exe.to_ascii_lowercase();
    let base = match base.as_str() {
        "obs64.exe" | "obs32.exe" => "obs",
        otro => otro.strip_suffix(".exe").unwrap_or(otro),
    };
    base.chars().take(15).collect()
}

/// PIDs de los procesos con ese ejecutable (sin distinguir mayúsculas).
pub fn pids(exe: &str) -> Vec<u32> {
    let buscado = nombre_linux(exe);
    let Ok(dir) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    dir.flatten()
        .filter_map(|e| {
            let pid: u32 = e.file_name().to_str()?.parse().ok()?;
            let comm = std::fs::read_to_string(e.path().join("comm")).ok()?;
            comm.trim().eq_ignore_ascii_case(&buscado).then_some(pid)
        })
        .collect()
}

pub fn corriendo(exe: &str) -> bool {
    !pids(exe).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nombres_de_windows_a_linux() {
        assert_eq!(nombre_linux("obs64.exe"), "obs");
        assert_eq!(nombre_linux("Serein.exe"), "serein");
        assert_eq!(
            nombre_linux("un-nombre-muy-largo-de-proceso"),
            "un-nombre-muy-l"
        );
    }
}
