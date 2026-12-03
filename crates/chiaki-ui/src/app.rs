//! AppShell: gpui-Fenster, NavRail, Seitenwechsel, Fokus-Verwaltung,
//! Toast-/Dialog-Stacks und die Backend-Event-Loop.
//!
//! Das globale App-Model ist die gpui-`Entity<AppShell>` — Seiten erhalten
//! in ihren `*_page()`-Funktionen `&mut AppShell` + `&mut Context<AppShell>`
//! und lesen/schreiben direkt die Felder (`shell.route`, `shell.toasts`, …).
//! Backend-Zugriff immer über `shell.backend`.

use std::time::Duration;

use gpui::{
    div, px, App, Context, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, Render, Styled,
    StyledImage as _, Window,
    prelude::FluentBuilder as _,
};

use crate::backend::{Backend, HostId, UiEvent};
use crate::components::{Dialog, ModalLayer, ToastData, ToastId, ToastView};
use crate::icons;
use crate::motion::{self, Transition};
use crate::pages;
use crate::theme;

// ---------------------------------------------------------------------------
// Route
// ---------------------------------------------------------------------------

/// Die 5 Bereiche der Informationsarchitektur (ui-v2-spec §2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    Home,
    Consoles,
    /// Extra: los últimos clips (sección de la barra lateral).
    Clips,
    Settings,
    Info,
    /// Stream-Ansicht zu einem Host (Connecting-Sequence/HUD).
    Stream(HostId),
}

impl Route {
    /// (Icon, Label, ist NavRail-Eintrag?) — Stream ist kein Rail-Eintrag.
    pub fn nav_items() -> [(Route, &'static str, &'static str); 4] {
        [
            (Route::Home, icons::paths::HOME, chiaki_i18n::t!("nav.home")),
            (Route::Consoles, icons::paths::CONSOLE, chiaki_i18n::t!("nav.consoles")),
            // Extra: Clips en la barra; «Acerca de» pasó abajo del todo (ver `crate::barra`).
            (Route::Clips, icons::paths::FILM, chiaki_i18n::t!("barra.clips")),
            (Route::Settings, icons::paths::SETTINGS, chiaki_i18n::t!("nav.settings")),
        ]
    }
}

// ---------------------------------------------------------------------------
// AppShell
// ---------------------------------------------------------------------------

/// Globales App-Model.
pub struct AppShell {
    pub backend: Backend,
    /// Aktuelle Route (Navigation).
    pub route: Route,
    /// Laufende Seitenwechsel-Transition (Fade+Slide).
    pub transition: Option<Transition>,
    /// Toast-Stack (unten rechts).
    pub toasts: Vec<ToastData>,
    /// Dialog-Stack (Modals; oberster = letzter Eintrag).
    pub dialogs: Vec<Dialog>,
    /// Registrierungs-Wizard offen (von der Konsolen-Seite gesetzt).
    pub show_regist_wizard: bool,
    /// Seitenzustand (Wizard-Formular, Konsolen-Filter, Kachel-Fokus-Handles,
    /// Manueller-Host-Formular) — CONTRACT-UI §5 erlaubt neue Shell-Felder.
    pub regist_wizard: pages::regist_wizard::WizardState,
    next_toast_id: u64,
    /// Fokus des Shells (Key-Dispatch-Wurzel).
    pub shell_focus: FocusHandle,
    /// Fokus-Handles der NavRail-Einträge (parallel zu Route::nav_items()).
    pub rail_focus: Vec<FocusHandle>,
    /// Home-Suchfeld (Filter für die Konsolen-Kacheln; ui-v3-Prototyp).
    pub home_search: String,
    pub home_search_focus: FocusHandle,
    /// Extra: paso de la bienvenida abierta (`None` = cerrada; ver `pages::bienvenida`).
    pub bienvenida: Option<u8>,
    /// Extra: lo que está en la portada de Inicio (id de `crate::dispositivos`; `None` = lo
    /// principal).
    pub inicio_sel: Option<String>,
    /// Extra: focos de las tarjetas de Inicio.
    pub focos_inicio: crate::components::Focos,
    /// Extra: «Ahora no» a la sugerencia de hacer principal la capturadora (hasta cerrar).
    pub sugerencia_captura_vista: bool,
    /// Extra: el menú del botón de perfil está abierto.
    pub menu_perfil: bool,
    pub foco_perfil: FocusHandle,
    pub focos_menu_perfil: crate::components::Focos,
    /// Extra: «¿Quién juega?» abierto (ver `pages::quien_juega`).
    pub quien_juega: Option<pages::quien_juega::Estado>,
    /// Extra: el editor de paletas abierto (ver `pages::editor_tema`).
    pub editor_tema: Option<pages::editor_tema::Estado>,
    /// Extra: Big Picture abierto (ver `pages::big_picture`).
    pub big_picture: Option<pages::big_picture::Estado>,
    /// Extra: entrar al Modo TV en el primer cuadro (abierto desde Big Picture).
    pub(crate) tv_al_abrir: bool,
    /// Extra: ¿ofrecer agregar Axolot a Steam? (una vez, ver `settings::steam::ofrecer`).
    ofrecer_steam: bool,
    /// Extra: moverse con el mando fuera del stream (ver `crate::navegacion_mando`).
    mando: crate::navegacion_mando::Mando,
    mando_pendiente: Vec<crate::navegacion_mando::Accion>,
    /// Extra: la versión nueva, si hay (la tarjeta de la barra lateral).
    pub(crate) actualizacion: crate::actualizacion::Estado,
}

impl AppShell {
    pub fn new(backend: Backend, cx: &mut Context<Self>) -> Self {
        // Extra: las extensiones y los temas de la comunidad (antes de elegir el tema y el
        // fondo guardados, que pueden ser de ellos).
        #[cfg(test)]
        let _tema = crate::theme::PRUEBAS.lock().unwrap_or_else(|e| e.into_inner());
        crate::extensiones::cargar();
        let temas = crate::theme::cargar_comunidad();
        {
            let s = backend.settings().lock().unwrap_or_else(|e| e.into_inner());
            crate::theme::usar(&s.plus_tema());
            crate::mascota::usar(&s.plus_ajolote());
            crate::fondos::desde_ajustes(&s);
            crate::mascota::en_pantallas_fijar(s.plus_inicio_ajolote());
        }
        let rail_focus = (0..Route::nav_items().len()).map(|_| crate::components::foco(cx)).collect();
        // FAKE-Stream-Smoke (StreamView-Agent): mit `CHIAKI_UI_FAKE_STREAM=1`
        // startet die App direkt in der Stream-Ansicht (Testpattern ohne
        // Konsole) —`=pin` fordert zusätzlich eine Fake-Login-PIN an. Ohne
        // diese Env startet die App IMMER auf Home — Verbinden ist bewusst
        // nur manuell per Klick (Auto-Connect beim Start wurde auf
        // Benutzerwunsch entfernt; siehe SETTINGS-AUDIT.md).
        let initial_route = if std::env::var("CHIAKI_UI_FAKE_STREAM")
            .map(|v| !v.is_empty() && v != "0")
            .unwrap_or(false)
        {
            Route::Stream(HostId::Address { host: "Fake stream".into() })
        } else {
            // Extra: `axolot --conectar <consola>` (acceso directo «Jugar PS5»).
            let pedida = {
                let s = backend.settings().lock().unwrap_or_else(|e| e.into_inner());
                crate::plus::consola_al_abrir(&s)
            };
            pedida.map(Route::Stream).unwrap_or(Route::Home)
        };
        // Extra: «¿Quién juega?» al abrir, cuando se pidió.
        let al_abrir_perfil = {
            let s = backend.settings().lock().unwrap_or_else(|e| e.into_inner());
            pages::quien_juega::al_arrancar(&s).filter(|_| crate::captura_ui::pedido().is_none())
        };
        // Extra: la primera vez pide idioma, estilo y cómo juegas (no si arranca jugando).
        let bienvenida = {
            let s = backend.settings().lock().unwrap_or_else(|e| e.into_inner());
            (!matches!(initial_route, Route::Stream(_))
                && pages::bienvenida::pendiente(&s)
                // Extra: ni en las capturas de diseño.
                && crate::captura_ui::pedido().is_none())
            .then_some(0)
        };

        let mut shell = Self {
            backend,
            route: initial_route,
            transition: None,
            toasts: Vec::new(),
            dialogs: Vec::new(),
            show_regist_wizard: false,
            regist_wizard: pages::regist_wizard::WizardState::new(cx),
            next_toast_id: 1,
            shell_focus: cx.focus_handle(),
            rail_focus,
            home_search: String::new(),
            home_search_focus: crate::components::foco(cx),
            bienvenida,
            inicio_sel: None,
            focos_inicio: Default::default(),
            sugerencia_captura_vista: false,
            menu_perfil: false,
            foco_perfil: crate::components::foco(cx),
            focos_menu_perfil: Default::default(),
            quien_juega: None,
            editor_tema: None,
            big_picture: None,
            tv_al_abrir: false,
            ofrecer_steam: true,
            mando: Default::default(),
            mando_pendiente: Vec::new(),
            actualizacion: Default::default(),
        };
        // Extra: ¿hay una versión nueva? (de fondo, unos segundos después de abrir).
        crate::actualizacion::al_abrir(&mut shell, cx);
        // Extra: aviso (sin bloquear) si algún tema de la comunidad no se cargó entero.
        crate::temas_comunidad::avisar(&mut shell, &temas, cx);
        if let Some(vista) = al_abrir_perfil {
            if !matches!(shell.route, Route::Stream(_)) && shell.bienvenida.is_none() {
                shell.quien_juega = Some(pages::quien_juega::al_arrancar_en(vista, cx));
            }
        }
        // Extra: abierto desde Big Picture, directo al Modo TV («¿Quién juega?» va encima).
        shell.tv_al_abrir = !matches!(shell.route, Route::Stream(_))
            && shell.bienvenida.is_none()
            && crate::captura_ui::pedido().is_none()
            && {
                let s = shell.backend.settings().lock().unwrap_or_else(|e| e.into_inner());
                pages::settings::steam::abrir_en_tv(&s)
            };
        // Extra: after an update, what changed (once).
        crate::novedades::al_abrir(&mut shell, cx);
        shell
    }

    // -- Navigation ---------------------------------------------------------

    /// Seitenwechsel mit Fade+Slide-12px-220ms-OutCubic (Spec §1.4).
    ///
    /// Stream-Ansicht-Lifecycle (StreamView-Agent): beim Verlassen von
    /// `Route::Stream` werden Fake-Thread + Session sauber gestoppt und das
    /// Stream-Global entfernt (`pages::stream::shutdown`).
    pub fn navigate(&mut self, route: Route, cx: &mut Context<Self>) {
        if self.route == route {
            return;
        }
        if matches!(self.route, Route::Stream(_)) && !matches!(route, Route::Stream(_)) {
            pages::stream::shutdown(&self.backend, cx);
        }
        tracing::debug!("Navigation: {:?} → {:?}", self.route, route);
        self.route = route;
        self.transition = Some(Transition::start_now());
        cx.notify();
    }

    // -- Toasts -------------------------------------------------------------

    /// Toast anzeigen (mit Auto-Timeout, außer timeout == 0).
    pub fn push_toast(&mut self, mut toast: ToastData, cx: &mut Context<Self>) {
        toast.id = self.next_toast_id;
        self.next_toast_id += 1;
        let id = toast.id;
        let timeout = toast.timeout;
        self.toasts.push(toast);
        if self.toasts.len() > 5 {
            self.toasts.remove(0); // Stack-Deckel (Spec: nichts hüpft)
        }
        cx.notify();
        if timeout > Duration::ZERO {
            spawn_toast_dismiss(id, timeout, cx);
        }
    }

    pub fn dismiss_toast(&mut self, id: ToastId, cx: &mut Context<Self>) {
        self.toasts.retain(|t| t.id != id);
        cx.notify();
    }

    // -- Dialoge ------------------------------------------------------------

    /// Dialog auf den Stack legen.
    pub fn push_dialog(&mut self, dialog: Dialog, cx: &mut Context<Self>) {
        self.dialogs.push(dialog);
        cx.notify();
    }

    /// Obersten Dialog schließen.
    pub fn pop_dialog(&mut self, cx: &mut Context<Self>) {
        self.dialogs.pop();
        cx.notify();
    }

    /// Button-Index im obersten Dialog gedrückt: `closes` → pop, dann Action.
    ///
    /// Bewusst als assoziierte Funktion mit `WeakEntity` + `&mut App`: Die
    /// Action läuft NACH dem `shell.update` (außerhalb des Entity-Borrows) —
    /// Dialog-Actions rufen selbst `shell.update` auf (Trennen → disconnect +
    /// navigate, Kontextmenü → connect). Ein Aufruf innerhalb dieses Updates
    /// wäre ein verbotener Re-Entry und bricht die App mit „cannot update
    /// AppShell while it is already being updated“ ab.
    pub fn invoke_dialog_button(
        shell: &gpui::WeakEntity<Self>,
        index: usize,
        window: &mut Window,
        cx: &mut App,
    ) {
        let action = shell
            .update(cx, |shell, cx| {
                // Action aus dem Dialog nehmen (Option::take braucht &mut);
                // pop erst nach dem Borrow-Scope.
                let (closes, action) = {
                    let Some(dialog) = shell.dialogs.last_mut() else { return None };
                    let Some(button) = dialog.buttons.get_mut(index) else { return None };
                    let action = button.action.take();
                    let closes = button.closes || action.is_some();
                    (closes, action)
                };
                if closes {
                    shell.dialogs.pop();
                    cx.notify();
                }
                Some(action)
            })
            // Result → Option (update) → Option (Closure) → Option (action).
            .ok()
            .flatten()
            .flatten();
        if let Some(action) = action {
            action(window, cx);
        }
    }

    /// Ist ein Dialog offen?
    pub fn has_dialog(&self) -> bool {
        !self.dialogs.is_empty()
    }

    // -- Esc / Fokus --------------------------------------------------------

    /// Esc = Zurück/Kontext abbrechen (Spec §1.3): Dialog zu → Stream
    /// (laufender Stream): Trennen-Bestätigung statt hartem Rausnavigieren
    /// (StreamView-Agent) → Route nach Home.
    pub fn handle_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pop_dialog_if_open(cx) {
            return;
        }
        // Extra: en el editor de paletas, Esc cierra sin guardar.
        if self.editor_tema.is_some() && !matches!(self.route, Route::Stream(_)) {
            pages::editor_tema::cerrar(self, cx);
            return;
        }
        // Extra: en «¿Quién juega?», Esc es «Atrás».
        if self.quien_juega.is_some() && !matches!(self.route, Route::Stream(_)) {
            pages::quien_juega::atras(self, cx);
            return;
        }
        // Extra: en «Agregar consola», Esc es «Atrás» (desde el primer paso, cerrar).
        if self.show_regist_wizard && !matches!(self.route, Route::Stream(_)) {
            pages::agregar::atras(self, cx);
            return;
        }
        // Extra: primero se cierra el menú de perfiles (y el foco vuelve a su botón).
        if self.menu_perfil {
            self.menu_perfil = false;
            self.foco_perfil.focus(window);
            cx.notify();
            return;
        }
        if pages::stream::maybe_open_disconnect_dialog(self, cx) {
            return;
        }
        if !matches!(self.route, Route::Home) {
            self.navigate(Route::Home, cx);
        }
    }

    fn pop_dialog_if_open(&mut self, cx: &mut Context<Self>) -> bool {
        if self.dialogs.is_empty() {
            false
        } else {
            self.dialogs.pop();
            cx.notify();
            true
        }
    }

    /// Tab/Shift-Tab: gpui-Fokuszyklus.
    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Extra: Big Picture: pestañas (Q/E, Re Pág/Av Pág), opciones (O) y salir (Esc).
        if self.big_picture.is_some()
            && !matches!(self.route, Route::Stream(_))
            && pages::big_picture::tecla(self, event.keystroke.key.as_ref(), window, cx)
        {
            return;
        }
        // Extra: con la bienvenida abierta, flechas, Enter y Esc son suyos.
        if self.bienvenida.is_some()
            && pages::bienvenida::tecla(self, event.keystroke.key.as_ref(), cx)
        {
            return;
        }
        match event.keystroke.key.as_ref() {
            "tab" => {
                if event.keystroke.modifiers.shift {
                    window.focus_prev();
                } else {
                    window.focus_next();
                }
            }
            "escape" => self.handle_escape(window, cx),
            // Extra: las flechas (y la cruceta del mando) mueven el foco, fuera del stream. Los
            // selectores y deslizadores usan ← y → antes, y no llegan hasta aquí.
            "up" | "left" if !matches!(self.route, Route::Stream(_)) => window.focus_prev(),
            "down" | "right" if !matches!(self.route, Route::Stream(_)) => window.focus_next(),
            _ => {}
        }
    }

    /// Extra: hace lo que pidió el mando (ver `crate::navegacion_mando`). Las flechas, ✕ y ○
    /// llegan como teclas, así valen igual que el teclado en cada pantalla. Se llama con
    /// `window.defer`, fuera del update del shell (las teclas vuelven a entrar en él).
    fn usar_mando(
        shell: gpui::WeakEntity<Self>,
        acciones: Vec<crate::navegacion_mando::Accion>,
        window: &mut Window,
        cx: &mut App,
    ) {
        use crate::navegacion_mando::Accion;
        // Con la ventana de atrás (jugando en otra, o con el visor de la capturadora delante),
        // el mando no es para Axolot.
        if !window.is_window_active() {
            return;
        }
        for accion in acciones {
            let en_stream = shell
                .update(cx, |s, _| matches!(s.route, Route::Stream(_)))
                .unwrap_or(true);
            if en_stream {
                return;
            }
            if let Some(tecla) = accion.tecla() {
                if !crate::navegacion_mando::enviar_tecla(window, cx, tecla) {
                    tracing::debug!("controller: could not send the key {tecla}");
                }
                continue;
            }
            let _ = shell.update(cx, |shell, cx| match accion {
                Accion::Opciones
                    if shell.big_picture.is_some()
                        && !shell.has_dialog()
                        && !shell.show_regist_wizard
                        && shell.quien_juega.is_none() =>
                {
                    pages::big_picture::opciones(shell, window, cx)
                }
                Accion::Anterior | Accion::Siguiente
                    if shell.big_picture.is_some()
                        && !shell.has_dialog()
                        && !shell.show_regist_wizard
                        && shell.quien_juega.is_none() =>
                {
                    let paso = if accion == Accion::Anterior { -1 } else { 1 };
                    pages::big_picture::cambiar_pestana(shell, paso, cx)
                }
                Accion::Opciones
                    if shell.route == Route::Home && !shell.has_dialog() && !shell.show_regist_wizard && shell.quien_juega.is_none() =>
                {
                    pages::portada::opciones_elegido(shell, cx)
                }
                Accion::Anterior | Accion::Siguiente
                    if !shell.has_dialog() && !shell.show_regist_wizard && shell.quien_juega.is_none() =>
                {
                    let items = Route::nav_items();
                    let n = items.len();
                    let i = items.iter().position(|(r, _, _)| *r == shell.route).unwrap_or(0);
                    let j = if accion == Accion::Anterior { (i + n - 1) % n } else { (i + 1) % n };
                    shell.navigate(items[j].0.clone(), cx);
                }
                _ => {}
            });
        }
    }

    // -- Backend-Events -----------------------------------------------------

    /// 1×/Frame: Backend-Event-Queue leeren und anwenden.
    pub fn apply_events(&mut self, cx: &mut Context<Self>) {
        for toast in crate::plus::toasts() {
            self.push_toast(toast, cx);
        }
        // Extra: los avisos de las extensiones con código y las que se detuvieron.
        crate::extensiones::revisar(self, cx);
        let events = self.backend.poll_events();
        if events.is_empty() {
            return;
        }
        for event in events {
            match event {
                UiEvent::HostFound(_)
                | UiEvent::HostRemoved { .. }
                | UiEvent::HostsChanged
                | UiEvent::Regist(_) => {
                    // Seiten lesen discovery.hosts() direkt beim Render —
                    // hier reicht ein Notify.
                    cx.notify();
                }
                UiEvent::Session { session_id, event } => {
                    // StreamView-Agent: Ist die Stream-Ansicht aktiv, verbraucht
                    // sie das Event (Connected/PIN/Keyboard/Quit → Flow- und
                    // Overlay-Logik inkl. eigener Toasts/Navigation). Ohne
                    // Stream-Ansicht greift der Fallback darunter.
                    if !pages::stream::forward_session_event(session_id, event.clone(), cx) {
                        self.on_session_event(event, cx);
                    }
                }
                UiEvent::Controller(ev) => {
                    // Extra: jugar solo con el mando cuenta como actividad (la pantalla no se
                    // apaga en medio del stream).
                    crate::despierta::mando(&ev, matches!(self.route, Route::Stream(_)));
                    // Extra: fuera del stream, el mando también mueve por la interfaz (salvo
                    // mientras Ajustes espera un botón para asignarlo).
                    let acciones = self.mando.procesar(&ev);
                    let asignando = cx
                        .try_global::<pages::settings::SettingsUiState>()
                        .is_some_and(|s| s.key_capture.is_some())
                        // Extra: tampoco con «Configurar controles…» abierto (L1/R1 no cambian de
                        // sección mientras se captura un botón).
                        || pages::settings::asignacion::abierta(cx);
                    if !matches!(self.route, Route::Stream(_)) && !asignando {
                        self.mando_pendiente.extend(acciones);
                    }
                    // Controller-Badges rendern bei Bedarf neu.
                    cx.notify();
                }
                UiEvent::Psn(psn) => {
                    // PSN-Remote-Flow (backend::psn): Geräteliste in den
                    // PsnHandle übernehmen, Connecting-Stufen an die
                    // Stream-Ansicht weiterleiten (falls aktiv).
                    match psn {
                        crate::backend::PsnUiEvent::Devices(devices) => {
                            self.backend.psn().apply_devices(devices);
                        }
                        crate::backend::PsnUiEvent::DevicesFailed(_) => {
                            // Fehler kommt zusätzlich als Toast-Event.
                        }
                        crate::backend::PsnUiEvent::Connecting(state) => {
                            self.backend.psn().apply_connect_state(state);
                            pages::stream::forward_psn_connect_state(state, cx);
                        }
                    }
                    cx.notify();
                }
                UiEvent::Toast(toast) => {
                    self.push_toast(toast, cx);
                }
                UiEvent::PsnNavegador { abrir } => {
                    // Solo lo envía la versión de Linux (en Windows el login es una WebView).
                    #[cfg(not(windows))]
                    crate::psn_login::abrir_dialogo_navegador(self, abrir, cx);
                    #[cfg(windows)]
                    let _ = abrir;
                }
            }
        }
    }

    fn on_session_event(
        &mut self,
        event: chiaki_core::session::SessionEvent,
        cx: &mut Context<Self>,
    ) {
        use chiaki_core::session::SessionEvent as E;
        cx.notify();
        match event {
            E::Quit { reason, reason_str } => {
                if chiaki_core::session::quit_reason_is_error(reason) {
                    self.push_toast(
                        ToastData::new(crate::components::ToastKind::Danger, chiaki_i18n::t!("app.connection_ended"))
                            .message(reason_str),
                        cx,
                    );
                }
            }
            E::LoginPinRequest { .. } => {
                self.push_toast(
                    ToastData::new(crate::components::ToastKind::Info, chiaki_i18n::t!("app.pin_required")),
                    cx,
                );
            }
            _ => {}
        }
    }
}

impl Focusable for AppShell {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.shell_focus.clone()
    }
}

impl Render for AppShell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Extra: tiempos de arranque (solo la primera vez).
        crate::arranque::al_dibujar(window);
        // Extra: el Modo TV pedido al abrir, cuando ya hay ventana.
        if std::mem::take(&mut self.tv_al_abrir) {
            tracing::info!("big picture: opened from Steam Big Picture");
            cx.defer_in(window, pages::big_picture::entrar);
        }
        if std::mem::take(&mut self.ofrecer_steam) {
            cx.defer_in(window, |shell, _, cx| pages::settings::steam::ofrecer(shell, cx));
        }
        // Backend-Events anwenden (Poll 1×/Frame — Spec-Architektur).
        self.apply_events(cx);

        // Transition weiterfahren (Frame-Treiben während 220 ms).
        let transition_active = self
            .transition
            .as_ref()
            .map(|t| !t.finished())
            .unwrap_or(false);
        if transition_active {
            window.request_animation_frame();
            cx.notify();
        }
        let progress = self.transition.as_ref().map(|t| t.progress()).unwrap_or(1.0);
        let slide_px = (1.0 - progress) * motion::SLIDE_DISTANCE_PX;

        // Shell-Fokus als Fallback für den globalen Key-Handler (Key-Dispatch
        // am Shell-Root, track_focus oben). Bedingt: NUR wenn nichts anderes
        // fokussiert ist. Ein bedingungsloses deferred focus() pro Frame — der
        // alte Stand — hat jede Nutzer-Fokusierung (z. B. Textfeld-Klick im
        // Registrierungs-Wizard) im nächsten Frame wieder überschrieben: Der
        // Fokus flappte Feld ↔ Shell, der Akzent-Rahmen verschwand und
        // Tastatureingaben landeten im Nichts (Root Cause des toten Tippens,
        // 11/2026). Nach window.blur() (Wizard Next/Back) kehrt der
        // Shell-Fokus so automatisch zurück und die globalen Tasten bleiben
        // lebendig.
        let focus = self.shell_focus.clone();
        window.defer(cx, move |window, cx| {
            if window.focused(cx).is_none() {
                focus.focus(window);
            }
        });

        // Extra: el ancho de la ventana, para las cuadrículas de las páginas.
        crate::pages::anotar_ventana(window);
        // Extra: ¿la interfaz va en modo táctil? (lo leen los componentes al dibujarse).
        let modo_tactil = self
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .modo_tactil();
        crate::tactil::anotar(window, modo_tactil);

        // Extra: lo que pidió el mando, fuera de este update (ver `usar_mando`).
        if !self.mando_pendiente.is_empty() {
            let acciones = std::mem::take(&mut self.mando_pendiente);
            let shell = cx.entity().downgrade();
            window.defer(cx, move |window, cx| Self::usar_mando(shell, acciones, window, cx));
        }

        // NavRail (Spec §1.2: schmale Icon-Rail links) — im Stream entfällt
        // sie (StreamView-Agent): Video/HUD laufen fensterfüllend (Spec §2.4
        // „Connecting-Sequence im Vollbild“/C++-Fullscreen-Stream).
        // Extra: «Agregar consola» va a pantalla completa y sin nada debajo (así Tab, las
        // flechas y el mando no se van a la página de atrás).
        let agregando = self.show_regist_wizard && !matches!(self.route, Route::Stream(_));
        // Extra: «¿Quién juega?» tapa todo (también «Agregar consola»), menos el stream.
        let quien = self.quien_juega.is_some() && !matches!(self.route, Route::Stream(_));
        // Extra: el editor de paletas también tapa todo (sin nada debajo, como «¿Quién juega?»).
        let editor = self.editor_tema.is_some() && !matches!(self.route, Route::Stream(_)) && !quien;
        // Extra: Big Picture va en lugar de la barra y la página (debajo del asistente).
        let bp = self.big_picture.is_some() && !matches!(self.route, Route::Stream(_)) && !agregando;
        let nav: gpui::AnyElement = if matches!(self.route, Route::Stream(_)) || agregando || quien || bp || editor {
            div().into_any_element()
        } else {
            crate::barra::barra(self, window, cx)
        };

        // Aktive Seite.
        let route = self.route.clone();
        let content: gpui::AnyElement = match route {
            _ if quien || editor => div().into_any_element(),
            _ if agregando => pages::agregar::capa(self, window, cx),
            _ if bp => pages::big_picture::capa(self, window, cx),
            Route::Home => pages::portada::page(self, window, cx).into_any_element(),
            Route::Clips => pages::clips::page(self, window, cx).into_any_element(),
            Route::Consoles => pages::consoles::page(self, window, cx).into_any_element(),
            Route::Settings => pages::settings::page(self, window, cx).into_any_element(),
            Route::Info => pages::info::page(self, window, cx).into_any_element(),
            Route::Stream(host) => pages::stream::page(self, host, window, cx).into_any_element(),
        };

        let capa_quien = quien.then(|| pages::quien_juega::capa(self, window, cx));
        let capa_editor = editor.then(|| pages::editor_tema::capa(self, window, cx));
        // Extra: bienvenida del primer arranque, encima de la página (debajo de avisos y diálogos).
        let bienvenida = self
            .bienvenida
            .map(|paso| pages::bienvenida::capa(self, paso, cx));

        // Toasts (unten rechts, absolute Overlay-Ebene).
        let toasts: Vec<gpui::AnyElement> = self
            .toasts
            .clone()
            .into_iter()
            .map(|toast| {
                let id = toast.id;
                ToastView::new(toast)
                    .on_dismiss(cx.listener(move |shell, _ev, _window, cx| {
                        shell.dismiss_toast(id, cx);
                    }))
                    .into_any_element()
            })
            .collect();

        // Dialog-Overlay (oberster Dialog des Stacks).
        let shell_weak = cx.entity().downgrade();
        let shell_weak_close = cx.entity().downgrade();
        let modal = self.dialogs.last().map(|dialog| {
            let view = dialog.view();
            let interactive = dialog.buttons.iter().any(|b| b.closes || b.action.is_some());
            let mut layer = ModalLayer::new(view);
            if interactive {
                let shell_weak = shell_weak.clone();
                layer = layer.on_button(move |index, window, cx: &mut App| {
                    AppShell::invoke_dialog_button(&shell_weak, index, window, cx);
                });
            }
            layer
                .on_close(move |_window, cx: &mut App| {
                    let _ = shell_weak_close.update(cx, |shell, cx| shell.pop_dialog(cx));
                })
                .into_any_element()
        });

        // GPU-Stream-Modus: Shell-Hintergrund transparent, damit das Video-
        // Fenster unter der gpui-Surface sichtbar bleibt (Stream-Seite malt
        // ihren Bereich selbst; außerhalb des Streams BG + Swoosh-Artwork).
        let gpu_stream = cx.has_global::<crate::pages::stream::state::StreamUiState>()
            && cx.global::<crate::pages::stream::state::StreamUiState>().gpu_active();
        let shell_bg = if gpu_stream { gpui::transparent_black() } else { theme::bg() };
        // Extra: a gallery background that isn't here yet is downloaded (once; see
        // `fondos::asegurar`). Meanwhile its preview shows.
        if let Some(tarea) = crate::fondos::asegurar(false, cx) {
            tarea.detach();
        }
        let raiz = div()
            .id("shell")
            .size_full()
            .flex()
            .flex_row()
            .bg(shell_bg)
            .text_color(theme::text_primary())
            .font_family(theme::FONT_FAMILY)
            .text_size(px(theme::SIZE_BODY))
            .key_context("Shell")
            .track_focus(&self.shell_focus)
            .on_key_down(cx.listener(Self::handle_key))
            .child(nav)
            .child(
                // Content-Spalte: im Nicht-Stream-Modus liegt das Swoosh-
                // Artwork (Prototyp-Hintergrund) unter dem Seiteninhalt.
                div()
                    .relative()
                    .flex_1()
                    .overflow_hidden()
                    .when_some(
                        // Extra: el fondo elegido, o el del tema (ver `fondos::imagen`).
                        matches!(self.route, Route::Home)
                            .then(crate::fondos::imagen)
                            .flatten(),
                        |el, (ruta, opacidad)| {
                        // Das Artwork gehört zur Home-Landing (Prototyp) —
                        // auf Arbeitsseiten (Settings etc.) bleibt der
                        // Hintergrund ruhig wegen der Textdichte.
                        // Extra: el fondo se elige en Extras → Apariencia.
                        el.child(
                            div()
                                .absolute()
                                .inset_0()
                                .child(
                                    gpui::img(ruta)
                                        .size_full()
                                        .object_fit(gpui::ObjectFit::Cover)
                                        // Abgedimmt, damit der Text lesbar bleibt.
                                        .opacity(opacidad),
                                ),
                        )
                    })
                    .child(
                        div()
                            .relative()
                            .size_full()
                            .opacity(progress)
                            .ml(px(slide_px))
                            .child(content),
                    ),
            )
            .children(bienvenida)
            .children(capa_quien)
            .children(capa_editor)
            .child(
                div()
                    .absolute()
                    .bottom_4()
                    .right_4()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(toasts),
            )
            .children(modal);
        // Extra (Linux): en GNOME (Wayland) el marco de la ventana lo dibuja la app.
        crate::ventana_linux::con_barra(raiz, window, cx)
    }
}

/// Toast-Auto-Timeout (gpui-Task; nach Ablauf Toast dismissen).
/// `Context::spawn` liefert die WeakEntity der Shell als erstes Argument.
fn spawn_toast_dismiss(id: ToastId, timeout: Duration, cx: &mut Context<AppShell>) {
    cx.spawn(async move |shell, cx| {
        cx.background_executor().timer(timeout).await;
        let _ = shell.update(cx, |shell, cx| shell.dismiss_toast(id, cx));
    })
    .detach();
}
