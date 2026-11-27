// SPDX-License-Identifier: AGPL-3.0-only
// Extra: Axolot en Linux.
//! Tiempo de CPU del proceso para los spikes, en Linux: `utime + stime` de `/proc/self/stat`
//! (en ticks de reloj; casi siempre 100 por segundo, `getconf CLK_TCK`).

const TICKS_POR_SEGUNDO: f64 = 100.0;

/// Verbrauchte CPU-Zeit des Prozesses (Kernel + User) in Sekunden.
pub fn process_cpu_time() -> f64 {
    let Ok(stat) = std::fs::read_to_string("/proc/self/stat") else {
        return 0.0;
    };
    // El nombre del proceso (campo 2) va entre paréntesis y puede tener espacios: se cuenta
    // desde el último `)`. Ahí empieza el campo 3, así que utime (14) y stime (15) son el 11.º
    // y el 12.º de lo que queda.
    let Some(resto) = stat.rsplit_once(')').map(|(_, r)| r) else {
        return 0.0;
    };
    let campos: Vec<&str> = resto.split_whitespace().collect();
    let tick = |i: usize| {
        campos
            .get(i)
            .and_then(|c| c.parse::<u64>().ok())
            .unwrap_or(0)
    };
    (tick(11) + tick(12)) as f64 / TICKS_POR_SEGUNDO
}
