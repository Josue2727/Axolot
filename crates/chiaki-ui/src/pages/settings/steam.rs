// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Extra: Ajustes › Stream › Opciones avanzadas › Steam.
//!
//! Dice si Axolot ya está en la biblioteca de Steam, y agrega, actualiza o quita sus accesos
//! (la app y el visor de capturadora). Apaga Steam Input para ellos (con un DualSense, Steam
//! se queda con el mando y se pierden la vibración HD, los gatillos, el giroscopio y el panel
//! táctil), y al abrir Axolot desde Big Picture empieza en el Modo TV.
//!
//! Steam lee sus archivos al abrirse y los reescribe al cerrarse, así que lo que se cambia con
//! Steam abierto no se ve o se pierde. En Windows, Axolot lo cierra un momento, aplica el
//! cambio y lo vuelve a abrir en la bandeja (ver `chiaki_steam::vida`), siempre después de
//! preguntar.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use chiaki_i18n::t;
use chiaki_steam::{SteamInput, SteamShortcuts};
use gpui::{AsyncApp, Context, WeakEntity};

use crate::app::AppShell;
use crate::components::{ButtonVariant, Dialog, DialogButton, ToastData, ToastKind};

use super::{action_row, info_row, toggle_row_shell, toggle_row_with, Section};

/// El nombre del acceso de la app en Steam.
const APP: &str = "Axolot";
/// Cada cuánto se vuelve a mirar la biblioteca de Steam mientras se ven los Ajustes.
const REFRESCO: Duration = Duration::from_secs(5);
/// Fabricante de los mandos de PlayStation (USB).
const SONY: u16 = 0x054c;

/// El proceso de Steam.
const PROCESO: &str = if cfg!(windows) { "steam.exe" } else { "steam" };

fn steam_abierto() -> bool {
    chiaki_plus::proceso::corriendo(PROCESO)
}

/// Las opciones con que se crea el acceso de la app (el perfil en uso, si hay).
fn opciones_app(perfil: &str) -> String {
    if perfil.is_empty() {
        String::new()
    } else {
        format!("--profile {perfil}")
    }
}

const OPCIONES_VISOR: &str = "--capturadora";

/// Lo que hay en la biblioteca de Steam.
#[derive(Debug, Clone, Default)]
struct Estado {
    hay_steam: bool,
    app: Option<Acceso>,
    visor: Option<Acceso>,
    steam_input_apagado: bool,
}

#[derive(Debug, Clone)]
struct Acceso {
    app_id: String,
    /// Abre este mismo exe (si se movió la carpeta, no).
    al_dia: bool,
}

impl Estado {
    fn ids(&self) -> Vec<String> {
        [&self.app, &self.visor].into_iter().flatten().map(|a| a.app_id.clone()).collect()
    }
}

static CACHE: Mutex<Option<(Instant, String, Estado)>> = Mutex::new(None);

/// Lo que hay en Steam para el perfil `perfil`, leído como mucho cada [`REFRESCO`] (los
/// Ajustes se dibujan en cada cuadro).
fn estado(perfil: &str) -> Estado {
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((cuando, de, e)) = cache.as_ref() {
        if de == perfil && cuando.elapsed() < REFRESCO {
            return e.clone();
        }
    }
    let e = leer(perfil);
    *cache = Some((Instant::now(), perfil.to_owned(), e.clone()));
    e
}

fn olvidar() {
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn leer(perfil: &str) -> Estado {
    let Ok(steam) = SteamShortcuts::open(None) else {
        return Estado::default();
    };
    let acceso = |nombre: &str, opciones: &str| {
        steam.find_shortcut(nombre, opciones).ok().flatten().and_then(|s| {
            Some(Acceso { app_id: s.app_id()?.to_owned(), al_dia: SteamShortcuts::points_here(&s) })
        })
    };
    let app = acceso(APP, &opciones_app(perfil));
    let visor = acceso(t!("settings.system.steam_capture_name"), OPCIONES_VISOR);
    let steam_input_apagado = app
        .as_ref()
        .is_some_and(|a| steam.steam_input(&a.app_id).is_ok_and(|v| v == SteamInput::Apagado));
    Estado { hay_steam: true, app, visor, steam_input_apagado }
}

/// ¿Hay un mando de PlayStation, conectado ahora o pasado por Steam Input?
fn hay_mando_playstation(shell: &AppShell) -> bool {
    chiaki_input::steam::dualsense_por_steam_input()
        || shell.backend.controllers().devices().iter().any(|(_, i)| i.vendor_id == Some(SONY))
}

/// ¿Empezar en el Modo TV? Si se abrió desde Big Picture (o la Steam Deck en modo juego) y no
/// se apagó en los Ajustes.
pub(crate) fn abrir_en_tv(s: &chiaki_settings::settings::Settings) -> bool {
    let es = |v: &str| std::env::var(v).is_ok_and(|x| x.trim() == "1");
    s.plus_tv_desde_steam()
        && chiaki_input::steam::bajo_steam()
        && (es("SteamTenfoot") || es("SteamGamepadUI"))
}

/// «Ofrecer un acceso directo en Steam» (Ajustes › General): después de configurar Axolot (al
/// terminar la bienvenida, al cerrar «¿Quién juega?» o al abrir) pregunta una sola vez si
/// agregarlo a la biblioteca de Steam. No pregunta si ya está, si no hay Steam, si se abrió
/// desde Steam ni si hay otra cosa encima.
pub(crate) fn ofrecer(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    // Las pruebas de la UI no miran el Steam de la PC.
    if cfg!(test)
        || shell.bienvenida.is_some()
        || shell.quien_juega.is_some()
        || shell.show_regist_wizard
        || !shell.dialogs.is_empty()
        || matches!(shell.route, crate::app::Route::Stream(_))
        || chiaki_input::steam::bajo_steam()
        || crate::captura_ui::pedido().is_some()
    {
        return;
    }
    let perfil = {
        let s = shell.backend.settings().lock().unwrap_or_else(|e| e.into_inner());
        if !s.add_steam_shortcut_ask() || s.plus_steam_ofrecido() {
            return;
        }
        s.current_profile()
    };
    let e = estado(&perfil);
    if !e.hay_steam || e.app.is_some() {
        return;
    }
    tracing::info!("steam: offering to add the shortcut");
    // Una sola vez, se conteste lo que se conteste.
    let r = shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .update(|s| s.set_plus_steam_ofrecido(true));
    if let Err(e) = r {
        tracing::warn!("steam: could not save settings: {e}");
    }
    mostrar_oferta(shell, cx, perfil);
}

/// El diálogo de [`ofrecer`] (también para el modo de captura de desarrollo).
pub(crate) fn mostrar_oferta(shell: &mut AppShell, cx: &mut Context<AppShell>, perfil: String) {
    let weak = cx.entity().downgrade();
    let dialogo = Dialog::new(
        "steam-ofrecer",
        t!("settings.system.steam_offer_title"),
        t!("settings.system.steam_offer_desc"),
    )
    .button(DialogButton::new(t!("settings.system.steam_offer_no"), ButtonVariant::Ghost))
    .button(
        DialogButton::new(t!("settings.system.steam_offer_yes"), ButtonVariant::Primary).action(move |_, cx| {
            let opciones = opciones_app(&perfil);
            let _ = weak.update(cx, |shell, cx| {
                let apagar_input = hay_mando_playstation(shell);
                pedir(shell, cx, Cambio::Agregar { visor: false, opciones, apagar_input });
            });
        }),
    );
    shell.push_dialog(dialogo, cx);
}

/// Lo que se pide desde los Ajustes.
#[derive(Debug, Clone)]
enum Cambio {
    /// Crear o actualizar un acceso; `apagar_input` también apaga Steam Input para él.
    Agregar { visor: bool, opciones: String, apagar_input: bool },
    /// Quitar todos los accesos de Axolot.
    Quitar,
    /// Steam Input apagado (`true`) o como en la configuración general.
    SteamInput(bool),
}

/// Lo que salió.
enum Hecho {
    Agregado { actualizado: bool, input_apagado: bool },
    Quitado(usize),
    SteamInput(bool),
}

pub(crate) fn section(shell: &mut AppShell, perfil: &str) -> Section {
    let e = estado(perfil);
    let mut steam = Section::new(t!("settings.system.section_steam"));

    let resumen: String = if !e.hay_steam {
        t!("settings.system.steam_none").into()
    } else {
        match (&e.app, &e.visor) {
            (None, _) => t!("settings.system.steam_missing").into(),
            (Some(a), _) if !a.al_dia => t!("settings.system.steam_moved").into(),
            (Some(_), Some(v)) if !v.al_dia => t!("settings.system.steam_moved").into(),
            (Some(_), Some(_)) => t!("settings.system.steam_in_both").into(),
            (Some(_), None) => t!("settings.system.steam_in").into(),
        }
    };
    steam.push(info_row(&resumen, "steam library biblioteca acceso shortcut estado status"));

    let perfil_app = perfil.to_owned();
    steam.push(action_row(
        "system-steam-shortcut",
        t!("settings.system.steam_shortcut"),
        Some(t!("settings.system.steam_shortcut_desc")),
        "steam shortcut library big picture acceso directo biblioteca",
        e.hay_steam,
        if e.app.is_some() { t!("settings.system.steam_update") } else { t!("settings.system.steam_create") },
        false,
        move |shell, cx| {
            let apagar_input = hay_mando_playstation(shell);
            pedir(shell, cx, Cambio::Agregar { visor: false, opciones: opciones_app(&perfil_app), apagar_input });
        },
    ));
    steam.push(action_row(
        "system-steam-capture",
        t!("settings.system.steam_capture"),
        Some(t!("settings.system.steam_capture_desc")),
        "steam capturadora capture card visor viewer acceso directo shortcut biblioteca library",
        e.hay_steam,
        if e.visor.is_some() { t!("settings.system.steam_update") } else { t!("settings.system.steam_create") },
        false,
        |shell, cx| {
            let apagar_input = hay_mando_playstation(shell);
            pedir(shell, cx, Cambio::Agregar { visor: true, opciones: OPCIONES_VISOR.into(), apagar_input });
        },
    ));
    steam.push(toggle_row_shell(
        "system-steam-input-off",
        t!("settings.system.steam_input_off"),
        Some(t!("settings.system.steam_input_off_desc")),
        "steam input mando control controller dualsense vibracion vibración rumble gatillos triggers giroscopio gyro apagar disable",
        e.app.is_some() || e.visor.is_some(),
        e.steam_input_apagado,
        |v, shell, cx| pedir(shell, cx, Cambio::SteamInput(v)),
    ));
    let tv = shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .plus_tv_desde_steam();
    steam.push(toggle_row_with(
        "system-steam-tv",
        t!("settings.system.steam_tv"),
        Some(t!("settings.system.steam_tv_desc")),
        "steam big picture deck tv modo mode pantalla completa fullscreen mando controller",
        e.hay_steam,
        tv,
        |v, s| s.set_plus_tv_desde_steam(v),
    ));
    steam.push(action_row(
        "system-steam-remove",
        t!("settings.system.steam_remove"),
        Some(t!("settings.system.steam_remove_desc")),
        "steam quitar borrar remove delete acceso shortcut biblioteca library",
        e.app.is_some() || e.visor.is_some(),
        t!("settings.system.steam_remove_button"),
        true,
        |shell, cx| pedir(shell, cx, Cambio::Quitar),
    ));
    if chiaki_input::steam::dualsense_por_steam_input() && !e.steam_input_apagado {
        steam.push(info_row(
            t!("settings.system.steam_input_on"),
            "steam input mando control controller dualsense vibracion vibración rumble gatillos triggers giroscopio gyro",
        ));
    } else {
        steam.push(info_row(
            t!("settings.system.steam_guide"),
            "steam input xbox 8bitdo guia guía guide select start ps",
        ));
    }
    steam
}

fn aviso(shell: &mut AppShell, cx: &mut Context<AppShell>, tipo: ToastKind, texto: impl Into<gpui::SharedString>) {
    shell.push_toast(ToastData::new(tipo, t!("settings.system.section_steam")).message(texto), cx);
}

/// Decide cómo aplicar `cambio` según Steam esté abierto o no, y pregunta antes de cerrarlo.
fn pedir(shell: &mut AppShell, cx: &mut Context<AppShell>, cambio: Cambio) {
    if SteamShortcuts::open(None).is_err() {
        aviso(shell, cx, ToastKind::Danger, t!("settings.system.steam_none"));
        return;
    }
    if !steam_abierto() {
        ejecutar(cx, cambio, false);
        return;
    }
    // Abierto desde Steam: cerrar Steam cerraría también a Axolot.
    if chiaki_input::steam::bajo_steam() {
        aviso(shell, cx, ToastKind::Warn, t!("settings.system.steam_from_steam"));
        olvidar();
        cx.notify();
        return;
    }
    if !chiaki_steam::vida::se_puede() {
        match cambio {
            // Como antes: se escribe ya y se ve al reiniciar Steam.
            Cambio::Agregar { visor, opciones, .. } => {
                ejecutar(cx, Cambio::Agregar { visor, opciones, apagar_input: false }, false);
            }
            _ => {
                aviso(shell, cx, ToastKind::Warn, t!("settings.system.steam_close_first"));
                olvidar();
                cx.notify();
            }
        }
        return;
    }
    let weak = cx.entity().downgrade();
    let mut dialogo = Dialog::new(
        "steam-reiniciar",
        t!("settings.system.steam_restart_title"),
        t!("settings.system.steam_restart_desc"),
    )
    .button(DialogButton::new(t!("common.cancel"), ButtonVariant::Ghost).action(|_, _| olvidar()));
    if let Cambio::Agregar { visor, opciones, .. } = &cambio {
        // Agregar también se puede sin cerrar Steam: aparece al reiniciarlo.
        let (visor, opciones, weak) = (*visor, opciones.clone(), weak.clone());
        dialogo = dialogo.button(
            DialogButton::new(t!("settings.system.steam_later"), ButtonVariant::Ghost).action(move |_, cx| {
                let cambio = Cambio::Agregar { visor, opciones: opciones.clone(), apagar_input: false };
                let _ = weak.update(cx, |_, cx| ejecutar(cx, cambio, false));
            }),
        );
    }
    dialogo = dialogo.button(
        DialogButton::new(t!("settings.system.steam_restart_button"), ButtonVariant::Primary).action(
            move |_, cx| {
                let cambio = cambio.clone();
                let _ = weak.update(cx, |shell, cx| {
                    aviso(shell, cx, ToastKind::Info, t!("settings.system.steam_closing"));
                    ejecutar(cx, cambio, true);
                });
            },
        ),
    );
    shell.push_dialog(dialogo, cx);
}

/// Aplica `cambio` de fondo; con `reiniciar`, cierra Steam antes y lo abre después.
fn ejecutar(cx: &mut Context<AppShell>, cambio: Cambio, reiniciar: bool) {
    // Con Steam cerrado (o cerrado y vuelto a abrir) el acceso ya se ve; si no, al reiniciarlo.
    let abierto_antes = steam_abierto();
    cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
        let r = cx
            .background_executor()
            .spawn(async move { aplicar_con_steam(&cambio, reiniciar) })
            .await;
        olvidar();
        let _ = this.update(cx, |shell, cx| {
            match r {
                Ok((hecho, reabierto)) => {
                    let texto: String = match hecho {
                        Hecho::Agregado { actualizado, input_apagado } => {
                            let base = match (actualizado, reabierto || !abierto_antes) {
                                (false, true) => t!("settings.system.steam_added_now"),
                                (true, true) => t!("settings.system.steam_updated_now"),
                                (false, false) => t!("settings.system.steam_added"),
                                (true, false) => t!("settings.system.steam_updated"),
                            };
                            if input_apagado {
                                format!("{base}. {}", t!("settings.system.steam_input_done_auto"))
                            } else {
                                base.to_owned()
                            }
                        }
                        Hecho::Quitado(0) => t!("settings.system.steam_removed_none").into(),
                        Hecho::Quitado(_) => t!("settings.system.steam_removed").into(),
                        Hecho::SteamInput(true) => t!("settings.system.steam_input_done_off").into(),
                        Hecho::SteamInput(false) => t!("settings.system.steam_input_done_on").into(),
                    };
                    aviso(shell, cx, ToastKind::Success, texto);
                }
                Err(e) => {
                    tracing::error!("steam: {e}");
                    let texto: String = match e {
                        chiaki_steam::SteamError::StillRunning { .. } => {
                            t!("settings.system.steam_still_open").into()
                        }
                        e => e.to_string(),
                    };
                    aviso(shell, cx, ToastKind::Danger, texto);
                }
            }
            cx.notify();
        });
    })
    .detach();
}

/// En el hilo de fondo. Devuelve lo hecho y si Steam se cerró y se volvió a abrir.
fn aplicar_con_steam(cambio: &Cambio, reiniciar: bool) -> Result<(Hecho, bool), chiaki_steam::SteamError> {
    let steam = SteamShortcuts::open(None)?;
    let cerrado = reiniciar
        && chiaki_steam::vida::cerrar(steam.steam_dir(), &steam_abierto, chiaki_steam::vida::ESPERA_AL_CERRAR)?;
    let r = aplicar(&steam, cambio);
    if cerrado {
        // Aunque el cambio haya fallado: Steam vuelve como estaba.
        if let Err(e) = chiaki_steam::vida::abrir(steam.steam_dir()) {
            tracing::warn!("steam: could not start Steam again: {e}");
        }
    }
    r.map(|h| (h, cerrado))
}

fn aplicar(steam: &SteamShortcuts, cambio: &Cambio) -> Result<Hecho, chiaki_steam::SteamError> {
    match cambio {
        Cambio::Agregar { visor, opciones, apagar_input } => {
            let nombre = if *visor { t!("settings.system.steam_capture_name") } else { APP };
            let artwork = chiaki_steam::Artwork {
                icon: Some(super::system::STEAM_ICONO),
                landscape: Some(super::system::STEAM_CAPSULA),
                portrait: Some(super::system::STEAM_PORTADA),
                hero: Some(super::system::STEAM_CABECERA),
                logo: Some(super::system::STEAM_LOGO),
            };
            let accion = steam.add_to_library(nombre, opciones, &artwork)?;
            let mut input_apagado = false;
            if *apagar_input && !steam_abierto() {
                let id = steam.find_shortcut(nombre, opciones)?.and_then(|s| s.app_id().map(str::to_owned));
                if let Some(id) = id {
                    match steam.set_steam_input(&[id.as_str()], SteamInput::Apagado) {
                        Ok(()) => input_apagado = true,
                        Err(e) => tracing::warn!("steam: could not turn Steam Input off: {e}"),
                    }
                }
            }
            tracing::info!("steam: shortcut {}", if *visor { "for the capture viewer" } else { "for the app" });
            Ok(Hecho::Agregado {
                actualizado: matches!(accion, chiaki_steam::SteamShortcutAction::Updated),
                input_apagado,
            })
        }
        Cambio::Quitar => {
            let visor = t!("settings.system.steam_capture_name");
            let (quitar, quedan): (Vec<_>, Vec<_>) = steam.all_shortcuts()?.into_iter().partition(|s| {
                let nombre = s.app_name().unwrap_or("");
                nombre.eq_ignore_ascii_case(APP) || nombre.eq_ignore_ascii_case(visor) || SteamShortcuts::points_here(s)
            });
            let quitados = quitar.len();
            if quitados > 0 {
                steam.update_shortcuts(&quedan)?;
                // Sus imágenes también (las puso Axolot al agregarlos).
                let imagenes: usize = quitar.iter().map(|s| steam.remove_artwork(s)).sum();
                tracing::info!("steam: removed {imagenes} artwork file(s)");
            }
            tracing::info!("steam: removed {quitados} shortcut(s)");
            Ok(Hecho::Quitado(quitados))
        }
        Cambio::SteamInput(apagar) => {
            let ids = leer_ids(steam).ids();
            if ids.is_empty() {
                return Err(chiaki_steam::SteamError::InvalidArgument("Axolot is not in the Steam library".into()));
            }
            let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
            let valor = if *apagar { SteamInput::Apagado } else { SteamInput::General };
            steam.set_steam_input(&refs, valor)?;
            Ok(Hecho::SteamInput(*apagar))
        }
    }
}

/// Los accesos de Axolot (de cualquier perfil) para cambiarles Steam Input.
fn leer_ids(steam: &SteamShortcuts) -> Estado {
    let visor = t!("settings.system.steam_capture_name");
    let mut app = None;
    let mut visor_acceso = None;
    for s in steam.all_shortcuts().unwrap_or_default() {
        let nombre = s.app_name().unwrap_or("");
        let Some(id) = s.app_id().map(str::to_owned) else { continue };
        let aqui = SteamShortcuts::points_here(&s);
        let es_visor = s.launch_options().unwrap_or("").contains(OPCIONES_VISOR);
        let acceso = Some(Acceso { app_id: id, al_dia: aqui });
        // El nombre del visor cambia con el idioma: también vale el exe con sus opciones.
        if nombre.eq_ignore_ascii_case(visor) || (aqui && es_visor) {
            visor_acceso = acceso;
        } else if nombre.eq_ignore_ascii_case(APP) || aqui {
            app = acceso;
        }
    }
    Estado { app, visor: visor_acceso, ..Estado::default() }
}

/// Con el Steam de verdad: solo a mano (`AXOLOT_STEAM_REAL=1`), porque abre y cierra Steam.
/// Antes copia `shortcuts.vdf` y `localconfig.vdf` en `AXOLOT_STEAM_RESPALDO`. No imprime rutas
/// (llevan el ID de la cuenta de Steam).
#[cfg(test)]
mod con_steam_real {
    use super::*;

    fn esperar(segundos: u64) {
        std::thread::sleep(Duration::from_secs(segundos));
    }

    #[test]
    #[ignore = "abre y cierra el Steam de verdad"]
    fn agregar_apagar_input_y_quitar() {
        if std::env::var("AXOLOT_STEAM_REAL").as_deref() != Ok("1") {
            return;
        }
        let respaldo = std::path::PathBuf::from(std::env::var("AXOLOT_STEAM_RESPALDO").expect("falta AXOLOT_STEAM_RESPALDO"));
        let steam = SteamShortcuts::open(None).expect("no hay Steam");
        std::fs::create_dir_all(&respaldo).unwrap();
        for (archivo, nombre) in
            [(steam.shortcut_file().to_path_buf(), "shortcuts.vdf"), (steam.local_config_file(), "localconfig.vdf")]
        {
            if archivo.is_file() {
                std::fs::copy(&archivo, respaldo.join(nombre)).unwrap();
            }
            std::fs::write(respaldo.join(format!("{nombre}.ruta")), archivo.to_string_lossy().as_bytes()).unwrap();
        }
        let perfil = "";
        olvidar();
        assert!(estado(perfil).app.is_none(), "Axolot ya estaba en Steam: no se prueba para no tocarlo");
        let abierto_al_empezar = steam_abierto();
        println!("Steam abierto al empezar: {abierto_al_empezar}");

        // 1. Steam abierto (en la bandeja), como lo tendría alguien.
        if !abierto_al_empezar {
            chiaki_steam::vida::abrir(steam.steam_dir()).unwrap();
            esperar(45);
        }
        assert!(steam_abierto(), "Steam no abrió");

        // 2. Agregar con Steam Input apagado, cerrando y abriendo Steam (lo de «Cerrar Steam y aplicar»).
        let inicio = Instant::now();
        let cambio = Cambio::Agregar { visor: false, opciones: opciones_app(perfil), apagar_input: true };
        let (hecho, reabierto) = aplicar_con_steam(&cambio, true).expect("agregar");
        println!("agregar: {:.1} s, Steam cerrado y vuelto a abrir: {reabierto}", inicio.elapsed().as_secs_f32());
        assert!(reabierto);
        assert!(matches!(hecho, Hecho::Agregado { actualizado: false, input_apagado: true }));
        esperar(3);
        assert!(steam_abierto(), "Steam no volvió a abrir");

        // 3. Que Steam lo lea al abrir y lo vuelva a escribir al cerrarse.
        esperar(45);
        let inicio = Instant::now();
        let cerrado = chiaki_steam::vida::cerrar(steam.steam_dir(), &steam_abierto, chiaki_steam::vida::ESPERA_AL_CERRAR)
            .expect("cerrar");
        println!("cerrar Steam: {:.1} s ({cerrado})", inicio.elapsed().as_secs_f32());
        olvidar();
        let e = estado(perfil);
        println!(
            "después de pasar por Steam: acceso {}, abre este exe {}, Steam Input apagado {}",
            e.app.is_some(),
            e.app.as_ref().is_some_and(|a| a.al_dia),
            e.steam_input_apagado
        );
        assert!(e.app.as_ref().is_some_and(|a| a.al_dia), "Steam borró o cambió el acceso");
        assert!(e.steam_input_apagado, "Steam no respetó Steam Input apagado");

        // 4. Volver a la configuración general y quitar (con Steam cerrado, sin reiniciarlo).
        assert!(matches!(aplicar_con_steam(&Cambio::SteamInput(false), false).expect("input").0, Hecho::SteamInput(false)));
        olvidar();
        assert!(!estado(perfil).steam_input_apagado);
        let (hecho, _) = aplicar_con_steam(&Cambio::Quitar, false).expect("quitar");
        assert!(matches!(hecho, Hecho::Quitado(1)));
        olvidar();
        assert!(estado(perfil).app.is_none());
        println!("quitado: sí");

        // 5. Steam como estaba.
        if abierto_al_empezar {
            chiaki_steam::vida::abrir(steam.steam_dir()).unwrap();
        }
        println!("Steam abierto al terminar: {}", abierto_al_empezar);
    }
}
