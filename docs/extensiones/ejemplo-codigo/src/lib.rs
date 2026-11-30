//! Contador de clips: el ejemplo de extensión con código de la guía.
//!
//! - Cuenta los clips de cada sesión y, si el ajuste `avisar` está encendido, avisa cada `cada`
//!   clips.
//! - Al terminar la sesión, si `resumen` está encendido, dice cuánto duró y cuántos clips se
//!   guardaron.
//! - Guarda en su almacén los clips y el tiempo de juego de todas las sesiones.
//! - Muestra los clips de la sesión en el HUD del stream (el widget `clips`) y agrega al menú del
//!   stream el comando `reiniciar`, que vuelve a contar desde cero (en gris mientras no hay
//!   ninguno).
//!
//! Licencia: MIT OR Apache-2.0.

use std::cell::Cell;

use extension_sdk::{ajustes, almacen, avisos, hud, menu, registro, Evento, Extension};

const CLIPS_TOTALES: &str = "clips.total";
const SEGUNDOS_TOTALES: &str = "segundos.total";
/// El widget y el comando (declarados en `extension.toml`).
const WIDGET: &str = "clips";
const REINICIAR: &str = "reiniciar";

thread_local! {
    /// Los clips de la sesión en curso.
    static EN_SESION: Cell<u64> = const { Cell::new(0) };
}

/// ¿Los avisos van en inglés?
fn en_ingles() -> bool {
    ajustes::valor("idioma").as_deref() == Some("en")
}

/// `1 h 05 min`, `12 min` o `40 s`.
fn duracion(segundos: u32) -> String {
    let (h, m, s) = (segundos / 3600, segundos / 60 % 60, segundos % 60);
    if h > 0 {
        format!("{h} h {m:02} min")
    } else if m > 0 {
        format!("{m} min")
    } else {
        format!("{s} s")
    }
}

/// Pone los clips de la sesión en el HUD y en la fila del comando (que solo se puede usar si hay
/// alguno).
fn mostrar(n: u64) {
    hud::poner_numero(WIDGET, n as f64);
    menu::poner_valor(REINICIAR, &format!("{n} clips"));
    menu::activar(REINICIAR, n > 0);
}

struct Contador;

impl Extension for Contador {
    fn iniciar() {
        registro::escribir(&format!(
            "ready: {} clips and {} played so far",
            almacen::numero(CLIPS_TOTALES),
            duracion(almacen::numero(SEGUNDOS_TOTALES).min(u64::from(u32::MAX)) as u32)
        ));
        // Sin sesión todavía: no hay nada que reiniciar.
        menu::activar(REINICIAR, false);
    }

    fn al_evento(e: Evento) {
        match e {
            Evento::SesionIniciada(_) => {
                EN_SESION.with(|n| n.set(0));
                mostrar(0);
            }
            Evento::ClipGuardado(_) => {
                let total = almacen::numero(CLIPS_TOTALES) + 1;
                let _ = almacen::guardar_numero(CLIPS_TOTALES, total);
                let n = EN_SESION.with(|n| {
                    n.set(n.get() + 1);
                    n.get()
                });
                mostrar(n);
                let cada = ajustes::numero("cada").unwrap_or(5).max(1) as u64;
                if ajustes::interruptor("avisar").unwrap_or(true) && n.is_multiple_of(cada) {
                    if en_ingles() {
                        avisos::notificar(
                            &format!("{n} clips"),
                            &format!("{n} clips this session ({total} in total)."),
                        );
                    } else {
                        avisos::notificar(
                            &format!("{n} clips"),
                            &format!("Llevas {n} clips en esta sesión ({total} en total)."),
                        );
                    }
                }
            }
            Evento::SesionTerminada(t) => {
                let total = almacen::numero(SEGUNDOS_TOTALES) + u64::from(t.segundos);
                let _ = almacen::guardar_numero(SEGUNDOS_TOTALES, total);
                let clips = EN_SESION.with(|n| n.replace(0));
                hud::ocultar(WIDGET);
                menu::poner_valor(REINICIAR, "");
                menu::activar(REINICIAR, false);
                if ajustes::interruptor("resumen").unwrap_or(true) {
                    let tiempo = duracion(t.segundos);
                    if en_ingles() {
                        avisos::notificar(
                            "Session over",
                            &format!("You played {tiempo} and saved {clips} clips."),
                        );
                    } else {
                        avisos::notificar(
                            "Sesión terminada",
                            &format!("Jugaste {tiempo} y guardaste {clips} clips."),
                        );
                    }
                }
            }
            _ => {}
        }
    }

    /// El comando del menú del stream: vuelve a contar los clips de la sesión desde cero.
    fn al_comando(comando: String) {
        if comando == REINICIAR {
            EN_SESION.with(|n| n.set(0));
            mostrar(0);
            registro::escribir("session counter reset from the stream menu");
        }
    }
}

extension_sdk::exportar!(Contador);
