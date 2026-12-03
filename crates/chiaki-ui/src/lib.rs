// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only-OpenSSL
//! chiaki-ui: GPUI-Oberfläche des chiaki-ng-Ports (Windows-only).
//!
//! Fundament-Architektur:
//! * [`theme`] — Design-System 1:1 aus `docs/ui-v2-spec.md` §3 (bindend).
//! * [`components`] — dünne gpui-Komponenten (neu gebaut, Spec §4;
//!   gpui-component bewusst NICHT verwendet — siehe components/mod.rs).
//! * [`backend`] — gpui-freier Backend-Layer (Settings/Discovery/Controller/
//!   Session) mit Poll-basiertem [`backend::UiEvent`]-Stream.
//! * [`app`] — AppShell-Entity: NavRail, Route-Switching (Fade+Slide 220 ms),
//!   Fokus/Esc-Handling, Toast-/Dialog-Stacks, Backend-Event-Loop.
//! * [`pages`] — Seitengerüste (Home/Konsolen/Einstellungen/Info/Stream +
//!   Registrierungs-Wizard), gefüllt von den Nachfolge-Agents gegen
//!   `CONTRACT-UI.md`.
//!
//! Einstieg für chiaki-app: [`run()`] — blockiert bis zum Fensterschluss
//! (gpui beendet die App mit dem letzten Fenster).

// Extra: versiones nuevas (la tarjeta de la barra lateral y actualizar al abrir).
mod actualizacion;
pub mod app;
// Extra: tiempos de arranque en el log.
pub mod arranque;
pub mod backend;
// Extra (rediseño): la imagen propia de un perfil (recortada y guardada en la carpeta de datos).
mod avatares;
// Extra: la barra lateral del rediseño (secciones, recientes y perfil).
mod barra;
// Extra: aviso de batería baja de los mandos.
mod bateria;
// Extra: ¿hay una capturadora conectada? (en segundo plano).
mod capturadora;
// Extra: los últimos clips (Inicio y la sección Clips).
mod clips_recientes;
// Extra: la pantalla no se apaga mientras se juega solo con el mando.
mod despierta;
pub mod components;
// Extra: tipo de consola (PS5, PS4, Xbox) con íconos genéricos.
pub mod consola;
// Extra: lo que se juega desde Inicio (PlayStation, Xbox y la capturadora), en orden.
mod dispositivos;
/// Extra: capturas de la interfaz para revisar el diseño (solo compilaciones de desarrollo).
pub mod captura_ui;
/// Extra: las extensiones (temas, fondos y traducciones sin código).
pub mod extensiones;
pub mod fondos;
/// Extra: the backgrounds gallery (CC0 and public-domain pictures, downloaded when chosen).
mod galeria;
/// Extra: search Openverse for a Home background (CC0 and public-domain pictures).
mod openverse;
/// Extra: what's new in each version (About, and a dialog after an update).
mod novedades;
pub mod icons;
// Extra: listas cortas en un valor del INI (viven en chiaki-settings: las usa también el visor).
pub(crate) use chiaki_settings::lista_ini;
// Extra: el ajolote en SVG con los colores del tema.
pub mod mascota;
// Extra: un cuadro de cada clip para Inicio (miniaturas y portada).
mod miniaturas;
pub mod motion;
// Extra: moverse por la interfaz con el mando.
mod navegacion_mando;
pub mod pages;
// Extra: perfiles («¿Quién juega?») y cambiar de perfil sin reiniciar.
mod perfiles;
// Extra: plantillas SVG de varios colores (ajolote y consolas).
mod plantilla_svg;
pub mod plus;
pub mod psn_login;
// Extra: lo último que jugaste (barra lateral).
mod recientes;
// Extra: temas de la comunidad (aviso al arrancar, abrir su carpeta, exportar).
mod temas_comunidad;
// Extra: pantallas táctiles (modo táctil, zonas que toman los toques, teclado en pantalla).
pub mod tactil;
pub mod theme;
// Extra (Linux): barra de título propia donde el escritorio no pone una (GNOME en Wayland).
mod ventana_linux;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{px, AppContext as _, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions};

pub use app::{AppShell, Route};

/// Startet die App (tracing + Settings + gpui-Fenster) und blockiert bis
/// zum Fensterschluss. chiaki-app braucht nur diesen Aufruf.
///
/// `profile` entspricht dem `--profile <name>`-Argument der C++-GUI
/// (QCommandLineOption "profile" in gui/src/main.cpp): Nicht-leere Namen
/// laden `profiles/<name>.ini` statt `settings.ini` (Steam-Launch-Options).
/// Extra: Inter (el texto) y Rubik (los títulos), como en la maqueta. Van dentro del exe,
/// recortadas a los caracteres latinos (el japonés y el chino siguen con las del sistema); las
/// dos con licencia SIL OFL 1.1 (ver `assets/fonts/LEEME.txt`).
fn cargar_fuentes(cx: &mut gpui::App) {
    let fuentes: Vec<std::borrow::Cow<'static, [u8]>> = vec![
        include_bytes!("../assets/fonts/Inter-Regular.ttf").as_slice().into(),
        include_bytes!("../assets/fonts/Inter-Medium.ttf").as_slice().into(),
        include_bytes!("../assets/fonts/Inter-SemiBold.ttf").as_slice().into(),
        include_bytes!("../assets/fonts/Inter-Bold.ttf").as_slice().into(),
        include_bytes!("../assets/fonts/Rubik-SemiBold.ttf").as_slice().into(),
        include_bytes!("../assets/fonts/Rubik-Bold.ttf").as_slice().into(),
    ];
    if let Err(e) = cx.text_system().add_fonts(fuentes) {
        tracing::warn!("fonts: could not load Inter and Rubik, using the system font: {e}");
    }
}

pub fn run(profile: Option<String>) -> gpui::Result<()> {
    // Extra: sin `--profile`, el perfil que se eligió la última vez en el selector (si sigue
    // existiendo). Solo lee la INI base.
    let profile = match chiaki_settings::settings::Settings::open(None) {
        Ok(base) => perfiles::al_abrir(profile.as_deref(), &base),
        Err(_) => profile,
    };
    perfiles::fijar_actual(profile.as_deref().unwrap_or(""));
    // Cada perfil tiene su idioma: `chiaki-app` puso el del principal antes de saber cuál se
    // abre.
    if let Some(p) = profile.as_deref().filter(|p| !p.is_empty()) {
        if let Ok(s) = chiaki_settings::settings::Settings::open(Some(p)) {
            chiaki_i18n::usar(&s.plus_idioma());
        }
    }
    // settings/log_verbose wird VOR dem tracing-Init gelesen (Peek, ohne
    // Migration): EnvFilter-Default debug statt info, wenn der Schalter an
    // ist. RUST_LOG überschreibt weiterhin alles.
    init_tracing(chiaki_settings::settings::Settings::peek_log_verbose(
        profile.as_deref(),
    ));
    install_panic_hook();
    arranque::fase("log setup");
    arranque::log_listo();

    let settings = Arc::new(Mutex::new(
        chiaki_settings::settings::Settings::open(profile.as_deref())?,
    ));
    arranque::fase("settings");
    // Extra: ajustes recomendados de GPU (RTX Video con una NVIDIA) la primera vez.
    if let Ok(mut s) = settings.lock() {
        plus::ajustes_gpu_recomendados(&mut s);
        arranque::fase("GPU summary");
        // Extra: resolución, fps, códec y extras según este PC (solo lo que nunca se guardó).
        plus::ajustes_del_equipo(&mut s);
        arranque::fase("stream settings for this PC");
    }

    // Extra: para las capturas de diseño, sin buscar consolas, sin mandos y sin PSN.
    let captura = captura_ui::pedido();
    if let Some(i) = captura.and_then(|c| c.idioma.as_deref()) {
        chiaki_i18n::usar(i);
    }
    let backend = match captura {
        Some(_) => backend::Backend::de_prueba(Arc::clone(&settings)),
        None => backend::Backend::start(Arc::clone(&settings))?,
    };
    arranque::fase("backend (discovery, controllers, PSN)");

    tracing::info!(
        "chiaki-ui starting (base: {}, profile: {})",
        chiaki_settings::app_paths::base_path().display(),
        profile.as_deref().unwrap_or(""),
    );

    // Extras: núcleos P, sin EcoQoS, temporizador 1 ms (lo que hacía el vigía de PS-WRAP).
    if captura.is_none() && settings.lock().map(|s| s.plus_rendimiento()).unwrap_or(true) {
        tracing::info!("plus: performance: {}", chiaki_plus::rendimiento::aplicar());
    }
    arranque::fase("process tuning");

    let app = Application::new().with_assets(icons::IconAssets);
    arranque::fase(if cfg!(windows) {
        "gpui setup (DirectX, DirectWrite)"
    } else {
        "gpui setup"
    });
    app.run(move |cx: &mut gpui::App| {
        arranque::fase("gpui launch");
        let backend_for_quit = backend.clone();
        cx.on_app_quit(move |_cx| {
            let backend = backend_for_quit.clone();
            async move {
                crate::plus::al_salir();
                crate::extensiones::al_salir();
                backend.shutdown();
            }
        })
        .detach();

        cargar_fuentes(cx);
        arranque::fase("fonts");

        // AppShell-Entity zuerst (Handle für die Event-Loop), dann Fenster.
        let shell: gpui::Entity<AppShell> = cx.new(|cx| AppShell::new(backend.clone(), cx));
        arranque::fase("app state");
        precargar_primera_pantalla(cx);

        let backend_for_close = backend.clone();
        let shell_for_close = shell.downgrade();
        let bounds = Bounds::centered(None, gpui::size(px(1280.0), px(800.0)), cx);
        let titulo: gpui::SharedString = match captura {
            Some(c) => c.titulo().into(),
            None => "Axolot".into(),
        };
        let ventana = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some(titulo),
                    // Extra: para capturar, sin marco (solo lo de dentro).
                    appears_transparent: captura.is_some(),
                    ..Default::default()
                }),
                // Extra: para capturar, escondida, sin activarse y sin botón en la barra de
                // tareas (ver `captura_ui`).
                focus: captura.is_none(),
                show: captura.is_none(),
                kind: if captura.is_some() {
                    gpui::WindowKind::PopUp
                } else {
                    gpui::WindowKind::Normal
                },
                window_min_size: Some(gpui::Size::new(px(960.0), px(560.0))),
                // Linux: el identificador con el que el escritorio une la ventana con su
                // .desktop (icono y nombre en el dock y en Alt+Tab).
                app_id: (!cfg!(windows)).then(|| "io.github.Josue2727.Axolot".to_owned()),
                window_decorations: ventana_linux::marco_pedido(),
                ..Default::default()
            },
            |window, cx| {
                // Close-Interception: gpui beendet den Prozess, sobald das
                // letzte Fenster zu ist — und `on_app_quit`-Futures bekommen
                // dafür nur 100 ms (gpui SHUTDOWN_TIMEOUT). Läuft beim Schließen
                // noch eine Session, würden Media-/GPU-Sink-Threads hart im
                // Prozess-Teardown sterben (D3D11/CUDA-Aufrufe im Entladen —
                // beobachteter stiller Absturz).
                //
                // X im STREAM (User-Wunsch 12.09.): die App schließt gar
                // nicht erst — der Stream fährt sauber herunter (navigate →
                // pages::stream::shutdown) und die UI kommt zurück. Der alte
                // Weg (Fenster-/Prozess-Teardown während laufendem Stream)
                // freezte und crashte zuverlässig.
                window.on_window_should_close(cx, move |_window, cx| {
                    let in_stream = shell_for_close
                        .read_with(cx, |sh, _| {
                            matches!(sh.route, crate::app::Route::Stream(_))
                        })
                        .unwrap_or(false);
                    if in_stream {
                        let _ = shell_for_close.update(cx, |sh, cx| {
                            // navigate() löst pages::stream::shutdown() aus:
                            // Session-Stop + Stream-Global + Fake-Threads.
                            sh.navigate(crate::app::Route::Home, cx);
                        });
                        return false; // Fenster bleibt offen.
                    }
                    // Kein Stream: Schließen = App-Ende; bounded Teardown zuerst.
                    // Extras: parar la grabación de OBS que abrimos (si no, sigue grabando).
                    crate::plus::al_salir();
                    crate::extensiones::al_salir();
                    backend_for_close.shutdown_bounded(Duration::from_secs(4));
                    true
                });
                shell.clone()
            },
        )
        .expect("failed to open main window");
        arranque::fase("first screen built and drawn");

        if let Some(c) = captura {
            #[cfg(windows)]
            captura_ui::empezar(c, ventana, shell.downgrade(), 1280.0, 800.0, cx);
            #[cfg(not(windows))]
            let _ = (c, ventana);
        } else {
            // Fenster-/Taskbar-Icon (ui-v3-Logo) — gpui 0.2.2 hat kein
            // window-icon-API, klassisch über WM_SETICON auf das HWND.
            set_window_icon();
            arranque::fase("window icon");
        }

        // Backend-Event-Loop: pollt die UiEventQueue und notifyt die Shell.
        spawn_backend_event_loop(shell.downgrade(), cx);
    });

    Ok(())
}

/// Extra: las imágenes de la primera pantalla (el ajolote del menú y el de Inicio, y el fondo)
/// se empiezan a dibujar mientras se crea la ventana, en los hilos de fondo de gpui. La ventana
/// las pide con las mismas rutas y gpui le da las mismas (su caché las junta); así aparecen
/// antes. El ajolote de Inicio, con sus difuminados, tarda ~100 ms en dibujarse.
fn precargar_primera_pantalla(cx: &mut gpui::App) {
    let tema = mascota::tema_actual();
    let pelaje = mascota::pelaje_de(tema);
    let ajolote = |pose, (ancho, alto)| {
        gpui::Resource::Embedded(mascota::ruta(pose, tema, pelaje, ancho, alto).into())
    };
    let mut recursos = vec![
        ajolote(mascota::Pose::Cabeza, mascota::TAM_MENU),
        ajolote(mascota::Pose::Cuerpo, mascota::TAM_INICIO),
    ];
    // El fondo de Inicio tal como lo pide `app.rs`: incrustado, o la imagen de un tema de la
    // comunidad («Según el tema»).
    if let Some((gpui::ImageSource::Resource(r), _)) = fondos::imagen() {
        recursos.push(r);
    }
    let tareas: Vec<_> = recursos
        .iter()
        .map(|r| cx.fetch_asset::<gpui::ImgResourceLoader>(r).0)
        .collect();
    cx.spawn(async move |_| {
        for t in tareas {
            let _ = t.await;
        }
        arranque::marca("first-screen images ready");
    })
    .detach();
}

#[cfg_attr(not(windows), allow(dead_code))]
const ICON_FILE: &[u8] = include_bytes!("../assets/logo.ico");

/// Die Bilddaten (PNG oder DIB) des Eintrags eines `.ico`, der zu `lado` Pixeln passt:
/// genau diese Größe, sonst die nächstgrößere, sonst die größte.
/// `CreateIconFromResourceEx` will ein einzelnes Bild, nicht die ganze Datei.
#[cfg_attr(not(windows), allow(dead_code))]
fn imagen_ico(ico: &[u8], lado: u32) -> Option<&[u8]> {
    let u16_en = |i: usize| Some(u16::from_le_bytes(ico.get(i..i + 2)?.try_into().ok()?));
    let u32_en = |i: usize| Some(u32::from_le_bytes(ico.get(i..i + 4)?.try_into().ok()?));
    if u16_en(0)? != 0 || u16_en(2)? != 1 {
        return None;
    }
    let entradas = (0..usize::from(u16_en(4)?)).filter_map(|n| {
        let e = 6 + 16 * n;
        // 0 bedeutet 256.
        let w = match *ico.get(e)? {
            0 => 256,
            w => u32::from(w),
        };
        let tam = usize::try_from(u32_en(e + 8)?).ok()?;
        let ini = usize::try_from(u32_en(e + 12)?).ok()?;
        Some((w, ico.get(ini..ini.checked_add(tam)?)?))
    });
    entradas
        .min_by_key(|&(w, _)| if w >= lado { (0, w) } else { (1, u32::MAX - w) })
        .map(|(_, datos)| datos)
}

/// Linux: el icono lo pone el escritorio a partir del archivo `.desktop` del paquete.
#[cfg(not(windows))]
fn set_window_icon() {}

/// Setzt das Fenster-/Taskbar-Icon aus dem eingebetteten Logo (Multi-Size-ICO),
/// klein und groß je mit dem passenden Bild. Fehler werden bewusst nur geloggt —
/// ein fehlendes Icon darf die App nicht killen.
#[cfg(windows)]
fn set_window_icon() {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetSystemMetrics, SendMessageW, ICON_BIG, ICON_SMALL, SM_CXICON,
        SM_CXSMICON, WM_SETICON,
    };

    let result = (|| -> windows::core::Result<()> {
        unsafe {
            let hwnd = FindWindowW(None, windows::core::w!("Axolot"))?;
            if hwnd.is_invalid() {
                return Err(windows::core::Error::from_win32());
            }
            for (cual, metrica) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
                let lado = GetSystemMetrics(metrica).max(16);
                let hicon = icono(lado)?;
                SendMessageW(hwnd, WM_SETICON, WPARAM(cual as usize), LPARAM(hicon.0 as isize));
            }
            Ok(())
        }
    })();
    if let Err(err) = result {
        tracing::debug!("Window icon not set: {err}");
    }
}

/// Ein `HICON` von `lado` Pixeln aus dem eingebetteten Logo.
#[cfg(windows)]
fn icono(lado: i32) -> windows::core::Result<windows::Win32::UI::WindowsAndMessaging::HICON> {
    use windows::Win32::UI::WindowsAndMessaging::{CreateIconFromResourceEx, LR_DEFAULTCOLOR};
    let datos = imagen_ico(ICON_FILE, lado.unsigned_abs())
        .ok_or_else(|| windows::core::Error::from_hresult(windows::Win32::Foundation::E_INVALIDARG))?;
    // SAFETY: `datos` ist ein einzelnes Bild aus dem eingebetteten ICO.
    unsafe { CreateIconFromResourceEx(datos, true, 0x0003_0000, lado, lado, LR_DEFAULTCOLOR) }
}

/// Backend-Event-Loop: tickt alle 100 ms, leert die UiEventQueue der Shell
/// und notifyt sie bei Treffern. Endet, wenn die Shell weg ist (App-Ende).
fn spawn_backend_event_loop(shell: gpui::WeakEntity<AppShell>, cx: &mut gpui::App) {
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(100))
                .await;
            match shell.update(cx, |shell, cx| {
                // Extra: «Al abrir Axolot» y «Despertar al abrir» (ver pages/inicio.rs).
                crate::pages::inicio::al_abrir(shell, cx);
                crate::bateria::vigilar(shell, cx);
                shell.apply_events(cx)
            }) {
                Ok(()) => {}
                Err(_) => break, // Shell weg → App beendet sich.
            }
        }
    })
    .detach();
}

// ---------------------------------------------------------------------------
// Panic-Hook: Panics landen in chiaki-ui.log UND panics.log — im
// Windows-Subsystem-Build wäre stderr verloren, und ein stiller Absturz
// (z. B. beim Stream-Teardown) war bislang nicht lokalisierbar.
// ---------------------------------------------------------------------------

/// Installiert den globalen Panic-Hook: Message + Thread + Stelle + Backtrace
/// gehen per `tracing::error!` in die normale Logdatei und zusätzlich direkt
/// (append, ohne tracing — der Hook muss auch funktionieren, wenn tracing
/// selbst in den Panic verwickelt ist) nach `panics.log` im Log-Ordner.
/// Der Default-Hook bleibt verkettet (stderr bei Konsolen-Starts).
fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "<unbekannt>".to_string());
        let payload = info.payload();
        let message = if let Some(s) = payload.downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = payload.downcast_ref::<String>() {
            s.clone()
        } else {
            "<non-string panic payload>".to_string()
        };
        let thread = std::thread::current();
        let report = format!(
            "PANIC in thread '{}' at {location}: {message}\n{}",
            thread.name().unwrap_or("<unnamed>"),
            std::backtrace::Backtrace::force_capture(),
        );
        tracing::error!("{report}");
        if std::fs::create_dir_all(chiaki_settings::app_paths::log_dir()).is_ok() {
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(chiaki_settings::app_paths::log_dir().join("panics.log"))
            {
                use std::io::Write as _;
                let stamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let _ = writeln!(file, "[unix {stamp}] {report}");
            }
        }
        default_hook(info);
    }));
}

// ---------------------------------------------------------------------------
// Logging: Datei (log_dir) + Konsole, Level via RUST_LOG (Default: info)
// ---------------------------------------------------------------------------

/// tracing-Subscriber: fmt-Layer auf Logdatei + stdout. `verbose` = der
/// settings/log_verbose-Schalter (Default-Level debug statt info); RUST_LOG
/// überschreibt weiterhin alles. Fehler werden ignoriert (App läuft auch
/// ohne Logdatei).
/// Log a consola + `data/log/chiaki-ui.log` (también lo usa el modo capturadora).
pub fn init_tracing(verbose: bool) {
    use tracing_subscriber::filter::LevelFilter;
    use tracing_subscriber::layer::SubscriberExt as _;
    use tracing_subscriber::util::SubscriberInitExt as _;

    let default_filter = if verbose { "debug" } else { "info" };
    // Linux: el backend gráfico de gpui (blade) y naga registran cada búfer y cada shader en
    // `info`; sin esto llenan el log al abrir la app.
    #[cfg(not(windows))]
    let default_filter = &format!("{default_filter},blade_graphics=warn,naga=warn");

    let file_layer = std::fs::create_dir_all(chiaki_settings::app_paths::log_dir())
        .ok()
        .and_then(|_| {
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(chiaki_settings::app_paths::log_dir().join("chiaki-ui.log"))
                .ok()
        })
        .map(|file| {
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(Mutex::new(FileWriter(Arc::new(file))))
        });

    let console_layer = tracing_subscriber::fmt::layer().with_writer(std::io::stdout);

    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(default_filter));
    // Extra: Xbox — con RUST_LOG=trace, str0m escribiría credenciales ICE y direcciones IP:
    // sus crates nunca pasan de debug (ver `chiaki_xbox::LOG_TOPE`).
    let mut filter = filter;
    if filter.max_level_hint().is_none_or(|n| n == LevelFilter::TRACE) {
        for tope in chiaki_xbox::LOG_TOPE {
            if let Ok(tope) = tope.parse() {
                filter = filter.add_directive(tope);
            }
        }
    }

    tracing_subscriber::registry()
        .with(filter)
        .with(file_layer)
        .with(console_layer)
        .with(servidor_grafico::capa())
        .init();
}

/// Linux: si el servidor gráfico desaparece (cierre de sesión, X11 o Xwayland caídos), gpui
/// 0.2.2 no termina: se queda dando vueltas y registra el mismo error de conexión sin parar. En
/// la prueba con Xvfb fueron 1,2 millones de avisos y 7 GB de log en un par de minutos. Esta
/// capa de tracing cuenta esos avisos y cierra el proceso cuando llegan en ráfaga.
mod servidor_grafico {
    // En Windows la capa no existe: el contador solo lo usan las pruebas.
    #![cfg_attr(windows, allow(dead_code))]

    /// Avisos de conexión perdida en [`VENTANA`] que bastan para darla por muerta.
    const LIMITE: u32 = 20;
    const VENTANA: std::time::Duration = std::time::Duration::from_secs(2);

    /// ¿Es el aviso que gpui repite cuando se cortó la conexión con el servidor gráfico?
    pub(crate) fn es_conexion_perdida(mensaje: &str) -> bool {
        mensaje.contains("error while polling for X11 events")
            || mensaje.contains("X11 connection: IOError")
    }

    /// Cuenta los avisos de una ráfaga: `true` cuando se llega al límite dentro de la ventana.
    #[derive(Default)]
    pub(crate) struct Rafaga {
        inicio: Option<std::time::Instant>,
        cuenta: u32,
    }

    impl Rafaga {
        pub(crate) fn apuntar(&mut self, ahora: std::time::Instant) -> bool {
            match self.inicio {
                Some(inicio) if ahora.duration_since(inicio) <= VENTANA => self.cuenta += 1,
                _ => {
                    self.inicio = Some(ahora);
                    self.cuenta = 1;
                }
            }
            self.cuenta >= LIMITE
        }
    }

    #[cfg(windows)]
    pub(crate) fn capa() -> tracing_subscriber::layer::Identity {
        tracing_subscriber::layer::Identity::new()
    }

    #[cfg(not(windows))]
    pub(crate) fn capa() -> Capa {
        Capa { rafaga: std::sync::Mutex::new(Rafaga::default()) }
    }

    #[cfg(not(windows))]
    pub(crate) struct Capa {
        rafaga: std::sync::Mutex<Rafaga>,
    }

    #[cfg(not(windows))]
    struct Mensaje(bool);

    #[cfg(not(windows))]
    impl tracing::field::Visit for Mensaje {
        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            if field.name() == "message" && es_conexion_perdida(value) {
                self.0 = true;
            }
        }

        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            if field.name() == "message" && es_conexion_perdida(&format!("{value:?}")) {
                self.0 = true;
            }
        }
    }

    #[cfg(not(windows))]
    impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Capa {
        fn on_event(
            &self,
            event: &tracing::Event<'_>,
            _ctx: tracing_subscriber::layer::Context<'_, S>,
        ) {
            let mut mensaje = Mensaje(false);
            event.record(&mut mensaje);
            if !mensaje.0 {
                return;
            }
            let muerta = self
                .rafaga
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .apuntar(std::time::Instant::now());
            if muerta {
                // Aquí no se puede usar tracing (estamos dentro de una capa).
                eprintln!("axolot: the display server connection was lost; exiting");
                std::process::exit(1);
            }
        }
    }

    #[cfg(test)]
    mod pruebas {
        use super::*;

        #[test]
        fn reconoce_el_aviso_de_gpui() {
            assert!(es_conexion_perdida(
                "error while polling for X11 events: X11 connection: IOError"
            ));
            assert!(!es_conexion_perdida("Discovery service started"));
        }

        #[test]
        fn solo_una_rafaga_cierra() {
            let t0 = std::time::Instant::now();
            let mut r = Rafaga::default();
            // Avisos sueltos, uno cada 3 s: nunca llegan al límite.
            for i in 0..100 {
                assert!(!r.apuntar(t0 + std::time::Duration::from_secs(3 * i)));
            }
            // Una ráfaga dentro de la ventana sí.
            let mut r = Rafaga::default();
            let mut cerro = false;
            for i in 0..LIMITE {
                cerro = r.apuntar(t0 + std::time::Duration::from_millis(u64::from(i)));
            }
            assert!(cerro);
        }
    }
}

/// `MakeWriter`-Adapter für eine geteilte Logdatei.
struct FileWriter(Arc<std::fs::File>);

impl std::io::Write for FileWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        (&*self.0).write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for FileWriter {
    type Writer = FileWriter;

    fn make_writer(&'a self) -> Self::Writer {
        FileWriter(Arc::clone(&self.0))
    }
}

#[cfg(test)]
mod pruebas_icono {
    use super::*;

    #[test]
    fn elige_la_imagen_del_tamano_justo() {
        for lado in [16, 20, 24, 32, 40, 48, 64, 256] {
            let datos = imagen_ico(ICON_FILE, lado).expect("imagen");
            assert!(datos.starts_with(b"\x89PNG"), "{lado}: no es PNG");
            // Ancho en la cabecera IHDR del PNG.
            let w = u32::from_be_bytes(datos[16..20].try_into().unwrap());
            let esperado = [16, 24, 32, 48, 64, 128, 256]
                .into_iter()
                .find(|&t| t >= lado)
                .unwrap();
            assert_eq!(w, esperado, "lado {lado}");
        }
        assert!(imagen_ico(ICON_FILE, 512).is_some(), "sin uno mayor, el más grande");
        assert!(imagen_ico(b"no es un ico", 32).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn windows_crea_los_iconos() {
        use windows::Win32::UI::WindowsAndMessaging::DestroyIcon;
        for lado in [16, 32, 48] {
            let h = icono(lado).expect("CreateIconFromResourceEx");
            assert!(!h.is_invalid());
            unsafe { DestroyIcon(h).unwrap() };
        }
    }
}
