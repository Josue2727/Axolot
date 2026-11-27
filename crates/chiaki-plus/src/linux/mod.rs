// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: Axolot en Linux.
//! Equivalentes de Linux de lo poco de la API de Windows que usan los extras, con los mismos
//! nombres para que el código común no cambie (solo el `use`).

use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const IDLE_PRIORITY_CLASS: u32 = 0x0000_0040;
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
const DETACHED_PROCESS: u32 = 0x0000_0008;
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;

/// `creation_flags` de Windows traducido: prioridad baja → `nice` 10; proceso aparte → grupo de
/// procesos propio (sigue vivo al cerrar Axolot). «Sin ventana» no hace falta en Linux.
pub(crate) trait CommandExt {
    fn creation_flags(&mut self, flags: u32) -> &mut Self;
}

impl CommandExt for Command {
    fn creation_flags(&mut self, flags: u32) -> &mut Self {
        use std::os::unix::process::CommandExt as _;
        if flags & (DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB) != 0 {
            self.process_group(0);
        }
        if flags & (BELOW_NORMAL_PRIORITY_CLASS | IDLE_PRIORITY_CLASS) != 0 {
            // SAFETY: entre fork y exec solo se hace una llamada al sistema (sin memoria ni
            // bloqueos), que es lo que permite `pre_exec`.
            unsafe {
                self.pre_exec(|| {
                    libc::setpriority(libc::PRIO_PROCESS, 0, 10);
                    Ok(())
                });
            }
        }
        self
    }
}

/// Linux no guarda (ni deja poner) la fecha de creación: se deja como está.
pub(crate) trait FileTimesExt {
    fn set_created(self, t: SystemTime) -> Self;
}

impl FileTimesExt for std::fs::FileTimes {
    fn set_created(self, _t: SystemTime) -> Self {
        self
    }
}

/// Hora local (año, mes, día, hora, minuto, segundo), como `GetLocalTime` de Windows.
pub(crate) fn hora_local() -> (u16, u16, u16, u16, u16, u16) {
    let ahora = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs()) as libc::time_t;
    // SAFETY: `tm` es una salida válida para `localtime_r`, que es reentrante.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&ahora, &mut tm) }.is_null() {
        return (1970, 1, 1, 0, 0, 0);
    }
    let c = |v: libc::c_int| u16::try_from(v).unwrap_or(0);
    (
        c(tm.tm_year + 1900),
        c(tm.tm_mon + 1),
        c(tm.tm_mday),
        c(tm.tm_hour),
        c(tm.tm_min),
        c(tm.tm_sec),
    )
}

/// ¿Tiene otro proceso abierto ese archivo? (Lo que en Windows dice abrirlo sin compartir.)
/// Mira `/proc/<pid>/fd`; dentro de Flatpak solo se ven los procesos del propio sandbox.
pub(crate) fn abierto_por_otro(p: &std::path::Path) -> bool {
    let Ok(buscado) = std::fs::canonicalize(p) else {
        return false;
    };
    let propio = std::process::id().to_string();
    let Ok(procesos) = std::fs::read_dir("/proc") else {
        return false;
    };
    procesos.flatten().any(|pr| {
        let nombre = pr.file_name();
        let Some(n) = nombre.to_str() else {
            return false;
        };
        if n == propio || !n.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        std::fs::read_dir(pr.path().join("fd")).is_ok_and(|fds| {
            fds.flatten()
                .any(|fd| std::fs::read_link(fd.path()).is_ok_and(|r| r == buscado))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hora_con_sentido() {
        let (a, m, d, h, mi, s) = hora_local();
        assert!(a >= 2024 && (1..=12).contains(&m) && (1..=31).contains(&d));
        assert!(h < 24 && mi < 60 && s < 61);
    }

    #[test]
    fn prioridad_baja_en_el_hijo() {
        let salida = Command::new("sh")
            .args(["-c", "cat /proc/self/stat"])
            .creation_flags(BELOW_NORMAL_PRIORITY_CLASS)
            .output()
            .expect("sh");
        let stat = String::from_utf8_lossy(&salida.stdout);
        // Campo 19 (nice), contando desde el que sigue al nombre entre paréntesis.
        let nice: i32 = stat
            .rsplit(')')
            .next()
            .unwrap()
            .split_whitespace()
            .nth(16)
            .unwrap()
            .parse()
            .unwrap();
        assert!(nice >= 10, "{stat}");
    }
}
