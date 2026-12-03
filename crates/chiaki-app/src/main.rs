// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! `chiaki` — Einstiegspunkt des chiaki-ng-Rust-Remaster (Windows-only).
//!
//! Initialisierungsreihenfolge wie `gui/src/main.cpp`:
//! 1. Kommandozeile parsen (`--profile <name>`, `--help` — im C++ erledigt
//!    das QCommandLineParser; Fehler → stderr + Exit 1, wie `process()`).
//! 2. `SetPriorityClass(GetCurrentProcess(), HIGH_PRIORITY_CLASS)` — senkt
//!    Scheduling-Jitter für die AV-kritischen Threads (main.cpp nach
//!    `chiaki_lib_init`). Rückgabewert ist auch im C++ ungeprüft; wir
//!    loggen ihn nur — Priorität ist kein Vorbedingung für Korrektheit.
//!    Kein `chiaki_lib_init`-Gegenstück nötig (Rust-Crates haben keine
//!    globale Init).
//! 3. `chiaki_ui::run(profile)` — blockiert bis zum Fensterschluss.
//!
//! Windows-GUI-Subsystem: Release-Builds werden ohne Konsolenfenster
//! gelinkt (`windows_subsystem = "windows"`) — Pendant zu `add_executable
//! (chiaki WIN32 …)` in gui/CMakeLists.txt. Debug-Builds behalten die
//! Konsole (stderr/--help bei der Entwicklung sichtbar). Abweichung im
//! Release dokumentiert: `--help`/Fehlertexte auf stderr landen (ohne
//! Konsole) im Nirvana — akzeptiert, denn Logs laufen weiterhin in die
//! Logdatei (`data/log/chiaki-ui.log`, chiaki-ui::init_tracing hängt den
//! File-Layer unabhängig vom Subsystem).
//!
//! DPI-Awareness entfällt bewusst: gpui 0.2.2 bettet über sein
//! Default-Feature `windows-manifest` ein Manifest mit
//! `PerMonitorV2`-DPI-Awareness in die exe ein
//! (resources/windows/gpui.manifest.xml); eine Laufzeit-Call wie
//! `SetProcessDpiAwareness` wäre doppelt.
//!
//! Fehlerbehandlung von `run()`: bewusst `std::eprintln` + Exit-Code 1
//! statt GUI-Dialog — schlägt der Start fehl (Settings/Backend/Fenster),
//! existiert die gpui-Infrastruktur ggf. noch gar nicht, und die Logs
//! (`data/log/chiaki-ui.log`) tragen die Details bereits mit tracing.

// Release-exe ohne Konsolenfenster (siehe Moduldoku); nur auf Windows —
// andere Targets kennen das Attribut nicht.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::process::ExitCode;

use chiaki_app::cli::{self, Args, Parsed};

fn main() -> ExitCode {
    // Extra: capturas de diseño (solo compilaciones de desarrollo): datos inventados en una
    // carpeta temporal, antes de leer ningún ajuste (ver `chiaki_ui::captura_ui`).
    chiaki_ui::captura_ui::preparar();
    // Extra (Linux): from here on the saved secrets (PSN tokens, console keys) are encrypted
    // with a key kept in the desktop keyring; see `chiaki_settings::llavero`. Before any
    // settings file is read, and for every mode (the app, the capture viewer, the headless
    // camera feed). `AXOLOT_SIN_LLAVERO=1` turns it off.
    #[cfg(not(windows))]
    chiaki_settings::llavero::usar_el_del_sistema();
    // Extra: tiempos de arranque en el log (ver `chiaki_ui::arranque`).
    chiaki_ui::arranque::empezar();
    let argv: Vec<String> = std::env::args().skip(1).collect();
    // Extra: `--sin-extensiones` / `--no-extensions` arranca sin cargar extensiones (por si una
    // rompe algo); se quita antes de leer el resto.
    let argv = con_modo_seguro(argv);
    // Axolot: idioma de la interfaz para todos los modos (Ajustes → Apariencia; vacío = el de
    // Windows).
    let idioma = chiaki_settings::Settings::open(None)
        .map(|s| s.plus_idioma())
        .unwrap_or_default();
    chiaki_ui::arranque::fase("settings (language)");
    chiaki_i18n::usar(&idioma);
    chiaki_ui::arranque::fase("translations");
    // Extra: `--importar-pswrap` copia consola registrada, tokens PSN y ajustes de PS-WRAP.
    if argv.iter().any(|a| a == "--importar-pswrap") {
        return importar_pswrap(argv.iter().any(|a| a == "--sin-dialogo"));
    }
    // Extra: `--resumen <video> <audio> <ms,...>` crea el resumen de una partida (lo lanza
    // la grabación en un proceso aparte para que termine aunque se cierre chiaki).
    if let Some(i) = argv.iter().position(|a| a == "--resumen") {
        chiaki_ui::init_tracing(false);
        let Some((video, marcas, audio)) = chiaki_plus::resumen::leer_argumentos(&argv[i + 1..])
        else {
            return ExitCode::from(2);
        };
        return match chiaki_plus::resumen::crear(&video, &marcas, audio) {
            Ok(r) => {
                tracing::info!("plus: summary ready {}", r.display());
                ExitCode::SUCCESS
            }
            Err(e) => {
                tracing::warn!("plus: summary failed: {e}");
                ExitCode::FAILURE
            }
        };
    }
    // Extra: `--comprimir <video> <calidad> [pid]` recomprime la partida completa al terminar
    // (tras el resumen, si lo hay); los clips quedan en calidad original.
    if let Some(i) = argv.iter().position(|a| a == "--comprimir") {
        chiaki_ui::init_tracing(false);
        let Some((video, calidad, tras)) = chiaki_plus::comprimir::leer_argumentos(&argv[i + 1..])
        else {
            return ExitCode::from(2);
        };
        return match chiaki_plus::comprimir::ejecutar(&video, calidad, tras) {
            Ok((antes, despues)) => {
                tracing::info!(
                    "plus: session recording compressed (quality {calidad}): {:.0} MB → {:.0} MB ({})",
                    antes as f64 / 1e6,
                    despues as f64 / 1e6,
                    video.display()
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                tracing::warn!("plus: could not compress session recording {}: {e}", video.display());
                ExitCode::FAILURE
            }
        };
    }
    // Extra: `--momentos …` busca los mejores momentos de las partidas completas y corta
    // clips para redes (horizontal + vertical con subtítulos). Ver `chiaki_plus::momentos`.
    if let Some(i) = argv.iter().position(|a| a == "--momentos") {
        return match chiaki_plus::momentos::ejecutar(&argv[i + 1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    // Extra: `--capturadora` juega por la capturadora HDMI (visor propio, sin Remote Play).
    if argv.iter().any(|a| a == "--capturadora") {
        return capturadora(&argv);
    }
    // Extra: `--jugar [consola]` = capturadora HDMI si está conectada; si no, Remote Play
    // directo a la consola (acceso «Jugar PS5»).
    let mut argv = argv;
    if let Some(i) = argv.iter().position(|a| a == "--jugar") {
        if hay_capturadora() {
            return capturadora(&argv);
        }
        argv[i] = "--conectar".to_owned();
    }
    // Extra: `--conectar <consola>` va directo al stream (se quita antes del parser original).
    if let Some(i) = argv.iter().position(|a| a == "--conectar") {
        argv.remove(i);
        let consola = if i < argv.len() && !argv[i].starts_with('-') {
            argv.remove(i)
        } else {
            String::new()
        };
        chiaki_ui::plus::conectar_al_abrir(consola);
    }
    match cli::parse(&argv) {
        Err(usage) => {
            // Wie QCommandLineParser::process(): Fehler + Hilfe, Exit 1.
            eprintln!("chiaki: {usage}\n\n{}", cli::help_text());
            ExitCode::from(1)
        }
        Ok(Parsed::Help) => {
            print!("{}", cli::help_text());
            ExitCode::SUCCESS
        }
        Ok(Parsed::Run(args)) => real_main(args),
    }
}

/// Quita las opciones del modo seguro de las extensiones y, si estaba alguna, lo activa.
fn con_modo_seguro(mut argv: Vec<String>) -> Vec<String> {
    if chiaki_extensiones::quitar_opcion_modo_seguro(&mut argv) {
        chiaki_extensiones::fijar_modo_seguro(true);
    }
    argv
}

fn real_main(args: Args) -> ExitCode {
    // Extra: en Linux es un no-op (ver la versión de abajo).
    init_process_priority();

    // Headless-Virtualcam-Modus (HANDOFF §8/V2): Session + Media-Pipeline
    // ohne gpui-Fenster — Video in die virtuelle Kamera, Ton bleibt lokal.
    if let Some(vcam_host) = args.virtualcam.clone() {
        return match chiaki_app::virtualcam_headless::run(vcam_host, args.profile.clone()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("axolot --virtualcam: {e}");
                tracing::error!("Headless virtualcam failed: {e}");
                ExitCode::from(1)
            }
        };
    }

    // Extra: si un visor de capturadora encendió AFMF y se cerró de golpe, se apaga (en un hilo;
    // sin la nota no hace nada y ni carga ADLX).
    #[cfg(windows)]
    std::thread::spawn(chiaki_captura::afmf::devolver_si_quedo);

    match chiaki_ui::run(args.profile) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            // Kein GUI-Dialog (Fenster existiert im Fehlerfall noch nicht);
            // Details stehen im Log, falls tracing schon initialisiert war.
            eprintln!("chiaki: fatal: {e}");
            ExitCode::from(1)
        }
    }
}

#[cfg(any(windows, target_os = "linux"))]
fn hay_capturadora() -> bool {
    chiaki_captura::hay_capturadora()
}

/// Otros sistemas: no hay visor de capturadora.
#[cfg(not(any(windows, target_os = "linux")))]
fn hay_capturadora() -> bool {
    false
}

#[cfg(not(any(windows, target_os = "linux")))]
fn capturadora(_argv: &[String]) -> ExitCode {
    chiaki_ui::init_tracing(false);
    tracing::error!("capture card: not available on this platform yet");
    mensaje(chiaki_i18n::t!("startup.capture_unsupported"), false);
    ExitCode::from(1)
}

/// Linux: visor de la capturadora HDMI (V4L2 + gpui). Opciones: `--ventana`, `--segundos N`,
/// `--dispositivo <ruta o nombre>`, `--audio <nombre de la entrada>`.
#[cfg(target_os = "linux")]
fn capturadora(argv: &[String]) -> ExitCode {
    let tiene = |f: &str| argv.iter().any(|a| a == f);
    let valor = |f: &str| {
        argv.iter()
            .position(|a| a == f)
            .and_then(|i| argv.get(i + 1))
            .filter(|v| !v.starts_with("--"))
            .cloned()
    };
    chiaki_ui::init_tracing(false);
    let op = chiaki_captura::linux::app::Opciones {
        segundos: valor("--segundos").and_then(|s| s.parse().ok()),
        ventana: tiene("--ventana"),
        dispositivo: valor("--dispositivo"),
        audio: valor("--audio"),
        sin_obs: tiene("--sin-obs"),
    };
    match chiaki_captura::linux::app::correr(op) {
        Ok(informe) => {
            tracing::info!("capture card: {}", informe.resumen());
            ExitCode::SUCCESS
        }
        Err(e) => {
            tracing::error!("capture card: {e}");
            mensaje(&chiaki_i18n::t!("startup.capture_failed", error = e), false);
            ExitCode::from(1)
        }
    }
}

/// Visor de la capturadora HDMI con grabación, clips (F9), TikTok y Discord.
/// Opciones: `--prueba` (imagen sintética), `--con-obs`, `--ventana`, `--segundos N`,
/// `--dispositivo <nombre>`.
#[cfg(windows)]
fn capturadora(argv: &[String]) -> ExitCode {
    let tiene = |f: &str| argv.iter().any(|a| a == f);
    let valor = |f: &str| {
        argv.iter()
            .position(|a| a == f)
            .and_then(|i| argv.get(i + 1))
            .filter(|v| !v.starts_with("--"))
            .cloned()
    };
    chiaki_ui::init_tracing(false);
    let rendimiento = chiaki_settings::Settings::open(None)
        .map(|s| s.plus_rendimiento())
        .unwrap_or(true);
    if rendimiento {
        tracing::info!("plus: performance: {}", chiaki_plus::rendimiento::aplicar());
    }
    let op = chiaki_captura::app::Opciones {
        prueba: tiene("--prueba"),
        segundos: valor("--segundos").and_then(|s| s.parse().ok()),
        ventana: tiene("--ventana"),
        dispositivo: valor("--dispositivo"),
        con_obs: tiene("--con-obs"),
    };
    match chiaki_captura::app::correr(op) {
        Ok(informe) => {
            tracing::info!("capture card: {}", informe.resumen());
            ExitCode::SUCCESS
        }
        Err(e) => {
            tracing::error!("capture card: {e}");
            mensaje(&chiaki_i18n::t!("startup.capture_failed", error = e), false);
            ExitCode::from(1)
        }
    }
}

/// Importa la configuración de PS-WRAP (registro) a `settings.ini` y lo cuenta en un
/// cuadro de mensaje (la exe de release no tiene consola). Nunca muestra claves ni tokens.
fn importar_pswrap(sin_dialogo: bool) -> ExitCode {
    let (texto, ok) = match chiaki_settings::Settings::open(None) {
        Err(e) => (chiaki_i18n::t!("startup.settings_open_failed", error = e), false),
        Ok(mut s) => match chiaki_plus::importar::importar(&mut s) {
            Err(e) => (e, false),
            Ok(inf) => match s.save() {
                Err(e) => (chiaki_i18n::t!("startup.settings_save_failed", error = e), false),
                Ok(()) => {
                    let mut t = chiaki_i18n::t!(
                        "startup.pswrap_imported",
                        consoles = if inf.consolas.is_empty() {
                            chiaki_i18n::t!("startup.none").to_owned()
                        } else {
                            inf.consolas.join(", ")
                        },
                        settings = inf.ajustes,
                        psn = if inf.tokens_psn { chiaki_i18n::t!("startup.yes") } else { chiaki_i18n::t!("startup.no") }
                    );
                    for a in &inf.avisos {
                        t.push_str(&format!("\n• {a}"));
                    }
                    (t, !inf.consolas.is_empty())
                }
            },
        },
    };
    if sin_dialogo {
        println!("{texto}");
    } else {
        mensaje(&texto, ok);
    }
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

#[cfg(windows)]
fn mensaje(texto: &str, ok: bool) {
    use windows::core::PCWSTR;
    use windows::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK,
    };
    let t: Vec<u16> = texto.encode_utf16().chain([0]).collect();
    let c: Vec<u16> = "Axolot".encode_utf16().chain([0]).collect();
    // SAFETY: cadenas terminadas en NUL que viven durante la llamada.
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(t.as_ptr()),
            PCWSTR(c.as_ptr()),
            MB_OK
                | if ok {
                    MB_ICONINFORMATION
                } else {
                    MB_ICONWARNING
                },
        );
    }
}

#[cfg(not(windows))]
fn mensaje(texto: &str, _ok: bool) {
    eprintln!("{texto}");
}

/// `SetPriorityClass(GetCurrentProcess(), HIGH_PRIORITY_CLASS)` — siehe
/// Moduldokumentation. Fehler werden nur geloggt (wie im C++).
#[cfg(windows)]
fn init_process_priority() {
    use windows::Win32::System::Threading::{
        GetCurrentProcess, SetPriorityClass, HIGH_PRIORITY_CLASS,
    };

    // SAFETY: GetCurrentProcess liefert das Pseudo-Handle des eigenen
    // Prozesses (-1, darf nicht geschlossen werden); SetPriorityClass
    // ändert nur die eigene Scheduling-Priorität. Keine Parameternvarianten.
    let result = unsafe {
        let process = GetCurrentProcess();
        SetPriorityClass(process, HIGH_PRIORITY_CLASS)
    };
    if let Err(e) = result {
        // tracing ist hier (noch) nicht initialisiert → stderr.
        eprintln!("chiaki: SetPriorityClass(HIGH_PRIORITY_CLASS) failed: {e}");
    }
}

#[cfg(not(windows))]
fn init_process_priority() {}

#[cfg(all(windows, test))]
mod tests {
    use super::*;

    /// Rauchtest der Priority-Class-Einrichtung: setzt HIGH_PRIORITY_CLASS
    /// und liest sie zur Kontrolle zurück. Bewusst `#[ignore]` (verändert
    /// den eigenen Prozess, kein hartes Assert — Windows kann die
    /// Priorität je nach Umgebung verweigern) und ohne Assert: Das
    /// Ergebnis wird nur ausgegeben, ein Fehlschlag von SetPriorityClass
    /// ist wie im C++ kein Fehlerpfad.
    #[test]
    #[ignore = "verändert die eigene Prozess-Priorität; Ergebnis nur beobachten"]
    fn priority_class_setup_roundtrip() {
        init_process_priority();

        use windows::Win32::System::Threading::{GetPriorityClass, GetCurrentProcess, HIGH_PRIORITY_CLASS};
        // SAFETY: eigenes Pseudo-Handle, reine Abfrage.
        let current = unsafe { GetPriorityClass(GetCurrentProcess()) };
        println!(
            "GetPriorityClass = {current:#x} (HIGH_PRIORITY_CLASS = {:#x})",
            HIGH_PRIORITY_CLASS.0
        );
    }
}
