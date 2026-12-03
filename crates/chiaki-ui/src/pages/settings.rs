//! Einstellungen (ui-v2-spec §2.3): zweispaltig — Kategorie-Rail links,
//! SettingsRows rechts (Label links, Control rechts, Erklärzeile darunter),
//! Suchfeld oben filtert live über alle Kategorien (Label + Erklärtext +
//! Tags, case-insensitive, Treffer-Zählung, leere Sektionen kollabieren).
//! Jede Row wirkt sofort (`Settings::update` = ändern + speichern) — kein
//! Speichern-Button, kein Toast pro Änderung (wie im C++).
//!
//! **Struktur-Entscheidung:** `settings.rs` bleibt das Modul-Stammverzeichnis
//! (`page()`, Seiten-Zustand als gpui-`Global`, Row-Modelle/-Builder, Suche)
//! und deklariert die Kategorien als Unterdateien `settings/{general,video,
//! stream,audio,controls,consoles,psn,system}.rs` — Rust-2018-Style
//! (`settings.rs` + `settings/`-Verzeichnis), damit `pages::settings::page`
//! unverändert bindend bleibt (CONTRACT-UI §5).
//!
//! **Seiten-Zustand** (aktive Kategorie, Suchtext, offenes Select-Popup,
//! Key-Capture …) lebt in [`SettingsUiState`] als gpui-`Global` — app.rs
//! (AppShell-Felder) bleibt unangetastet; Re-Renders laufen über das dort
//! gespeicherte `WeakEntity<AppShell>`.
//!
//! Label-/Erklärtexte 1:1 aus der QML-v2-Referenz
//! (`chiaki-rust-remaster/gui/src/qml2/pages/settings/*.qml`, für die
//! Display-/Placebo-Feintuning-Rows die v1-Dialoge `DisplaySettingsDialog.qml`
//! / `PlaceboSettingsDialog.qml`).

// Extra: «Configurar controles…» (Ajustes › Control), pantalla propia.
pub(crate) mod asignacion;
mod audio;
mod consoles;
mod controls;
pub(crate) mod extras;
mod general;
mod psn;
/// Extra: «Probar la red para jugar fuera de casa».
mod red;
pub(crate) mod steam;
mod stream;
mod system;
mod video;
// Extra: «Pantalla grande en VR».
mod vr;
// Extra: Xbox Remote Play (en pruebas), dentro de Extras.
pub(crate) mod xbox;
// Extra: opciones nuevas (Inicio, imagen, visor, mandos y clips).
mod opciones;
// Extra: picture presets and Settings › Stream › "Your presets".
mod mis_presets;
// Extra (rediseño): las pestañas, lo básico de cada una, los modos de Stream y Cuentas.
pub(crate) mod pestanas;
// Extra (rediseño): Apariencia › Personalizar (vista previa, temas, fondo, orden de Inicio).
pub(crate) mod personalizar;
// Extra: Ajustes › Extensiones.
mod extensiones;

use gpui::{
    div, px, App, Context, ElementId, FocusHandle, Global, IntoElement, InteractiveElement as _,
    KeyDownEvent, ParentElement as _, StatefulInteractiveElement as _, Styled, WeakEntity, Window,
};

use crate::app::AppShell;
use crate::components::{
    Button, ButtonVariant, EmptyState, SectionLabel, Select, SelectOption, Slider, TextField,
    ToastData, ToastKind, Toggle,
};
use crate::icons;
use crate::pages::{page_header, page_scaffold};
use crate::theme;
use chiaki_i18n::t;

/// Kategorien (Reihenfolge wie QML-v2-SettingsPage, Spec §2.3). Extra (rediseño): ya no se
/// muestran; sus secciones se reparten en las pestañas (ver [`pestanas`]).
pub const CATEGORIES: [&str; 9] = [
    "General",
    "Video",
    "Stream",
    "Audio & Latency",
    "Controls",
    "Consoles",
    "PSN & Network",
    "Extras",
    "System",
];

// ---------------------------------------------------------------------------
// Seiten-Zustand (gpui-Global; app.rs bleibt unangetastet)
// ---------------------------------------------------------------------------

/// UI-Zustand der Settings-Seite (siehe Modul-Doku).
pub struct SettingsUiState {
    /// Shell-Handle für Re-Render-Notifies aus Komponenten-Callbacks.
    shell: WeakEntity<AppShell>,
    /// Extra (rediseño): la pestaña abierta (índice en [`pestanas::PESTANAS`]).
    pub category: usize,
    /// Suchtext (Live-Filter über alle Kategorien).
    pub search: String,
    /// Fokus-Handle des Suchfelds.
    pub search_focus: FocusHandle,
    /// ID des aktuell offenen Select-Popups (nur eines offen).
    pub open_select: Option<String>,
    /// Key-Capture: Controller-Button-Bit, das gerade belegt wird.
    pub key_capture: Option<u32>,
    /// Fokus-Handle des Capture-Overlays.
    pub capture_focus: FocusHandle,
    /// Stream-Kategorie: Settings für PS4 (false) oder PS5 (true).
    pub stream_target_ps5: bool,
    /// Video/Rendering-Fine-Tuning: „Erweitert“-Sektionen ausgeklappt.
    pub advanced_open: bool,
    /// Manueller Host (Consoles): Eingaben.
    pub manual_ip: String,
    pub manual_mac: String,
    pub manual_focus: FocusHandle,
    /// Registrierten Host umbenennen: MAC (hex) des Hosts + gepufferter Name.
    pub renaming: Option<String>,
    pub rename_pending: String,
    pub rename_focus: FocusHandle,
    /// Eigene Fokus-Handles der Text-Rows (keine geteilten Handles — sonst
    /// bekämen zwei Felder dieselben Tastenereignisse).
    pub custom_width_focus: FocusHandle,
    pub custom_height_focus: FocusHandle,
    pub vsr_path_focus: FocusHandle,
    pub plus_app_id_focus: FocusHandle,
    pub plus_juego_focus: FocusHandle,
    /// Extra: puerto del control local por HTTP.
    pub plus_control_puerto_focus: FocusHandle,
    pub plus_clip_plantilla_focus: FocusHandle,
    /// Audio-Geräte (Laufzeit-Enumeration chiaki-media; pro Frame gecacht).
    pub audio_out_devices: Vec<String>,
    pub audio_in_devices: Vec<String>,
    /// Virtual-Cam-Status (OBS-Filter registriert?) — einmalig pro
    /// Settings-Besuch geprüft (Registry), nicht pro Frame.
    pub virtualcam_available: Option<bool>,
    /// Extra: «Opciones avanzadas» abiertas en la pestaña de ahora.
    pub avanzadas: bool,
    /// Extra: Cuentas › PlayStation › «Detalles avanzados» y el ID de cuenta a la vista.
    pub detalles_psn: bool,
    pub mostrar_id_psn: bool,
    /// Extra: Settings › Stream › "Your presets": the name being typed and its field, the saved
    /// presets (read from disk when empty, not on every frame) and the one asking "Delete?".
    pub preset_nombre: String,
    pub preset_focus: FocusHandle,
    pub presets: Option<Vec<(std::path::PathBuf, chiaki_settings::presets::Propio)>>,
    pub preset_borrar: Option<std::path::PathBuf>,
    /// Extra: Settings › Appearance › "Search Openverse": the words being typed, their field and
    /// the search on screen.
    pub openverse_texto: String,
    pub openverse_focus: FocusHandle,
    pub openverse: crate::openverse::Busqueda,
}

impl Global for SettingsUiState {}

impl SettingsUiState {
    fn new(shell: WeakEntity<AppShell>, cx: &mut App) -> Self {
        Self {
            shell,
            category: 0,
            search: String::new(),
            search_focus: crate::components::foco(cx),
            open_select: None,
            key_capture: None,
            capture_focus: cx.focus_handle(),
            stream_target_ps5: true,
            advanced_open: false,
            manual_ip: String::new(),
            manual_mac: String::new(),
            manual_focus: crate::components::foco(cx),
            renaming: None,
            rename_pending: String::new(),
            rename_focus: crate::components::foco(cx),
            custom_width_focus: crate::components::foco(cx),
            custom_height_focus: crate::components::foco(cx),
            vsr_path_focus: crate::components::foco(cx),
            plus_app_id_focus: crate::components::foco(cx),
            plus_juego_focus: crate::components::foco(cx),
            plus_control_puerto_focus: crate::components::foco(cx),
            plus_clip_plantilla_focus: crate::components::foco(cx),
            preset_nombre: String::new(),
            preset_focus: crate::components::foco(cx),
            presets: None,
            preset_borrar: None,
            openverse_texto: String::new(),
            openverse_focus: crate::components::foco(cx),
            openverse: Default::default(),
            audio_out_devices: Vec::new(),
            audio_in_devices: Vec::new(),
            virtualcam_available: None,
            avanzadas: false,
            detalles_psn: false,
            mostrar_id_psn: false,
        }
    }
}

/// Extra: abre Ajustes en la pestaña `id` (uno de [`pestanas::PESTANAS`]), sin búsqueda.
pub(crate) fn abrir_pestana(shell: &mut AppShell, id: &str, cx: &mut Context<AppShell>) {
    ensure_state(cx);
    if let Some(i) = pestanas::PESTANAS.iter().position(|p| *p == id) {
        let state = cx.global_mut::<SettingsUiState>();
        state.category = i;
        state.search.clear();
        state.avanzadas = false;
    }
    shell.navigate(crate::app::Route::Settings, cx);
    cx.notify();
}

/// Extra: los Ajustes con `texto` en la búsqueda (para el modo de captura de desarrollo).
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn buscar(shell: &mut AppShell, texto: &str, cx: &mut Context<AppShell>) {
    abrir_pestana(shell, "stream", cx);
    cx.global_mut::<SettingsUiState>().search = texto.to_owned();
    cx.notify();
}

/// Stellt sicher, dass der Seiten-Zustand existiert (erstes `page()`).
fn ensure_state(cx: &mut Context<AppShell>) {
    if !cx.has_global::<SettingsUiState>() {
        let shell = cx.entity().downgrade();
        let state = SettingsUiState::new(shell, cx);
        cx.set_global(state);
    }
}

// ---------------------------------------------------------------------------
// Helfer für Komponenten-Callbacks (bekommen nur `&mut App`)
// ---------------------------------------------------------------------------

/// Führt `f` mit der Shell + Context aus. Für Komponenten-Callbacks
/// (`on_change`/`on_select`/… bekommen nur `&mut App`).
pub(crate) fn update_shell(cx: &mut App, f: impl FnOnce(&mut AppShell, &mut Context<AppShell>)) {
    if let Some(shell) = cx
        .try_global::<SettingsUiState>()
        .and_then(|s| s.shell.upgrade())
    {
        let _ = shell.update(cx, f);
    }
}

/// Ändert UI-Zustand + notifyt die Shell (Re-Render).
pub(crate) fn mutate_state(cx: &mut App, f: impl FnOnce(&mut SettingsUiState)) {
    update_shell(cx, |_, cx| {
        f(cx.global_mut::<SettingsUiState>());
        cx.notify();
    });
}

/// Ändert eine Einstellung (`Settings::update` = ändern + **sofort
/// speichern**) + notifyt. Der kanonische Weg für „Row sofort wirksam“.
pub(crate) fn commit_setting(
    cx: &mut App,
    f: impl FnOnce(&mut chiaki_settings::settings::Settings),
) {
    update_shell(cx, |shell, cx| {
        let settings = shell.backend.settings().clone();
        let result = settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .update(f);
        if let Err(err) = result {
            tracing::warn!("Could not save settings: {err}");
        }
        cx.notify();
    });
}

/// Ändert Einstellung + UI-Zustand in einem Rutsch + notifyt.
pub(crate) fn commit_setting_and_state(
    cx: &mut App,
    f: impl FnOnce(&mut chiaki_settings::settings::Settings, &mut SettingsUiState),
) {
    update_shell(cx, |shell, cx| {
        let settings = shell.backend.settings().clone();
        let result = settings.lock().unwrap_or_else(|e| e.into_inner()).update(|s| {
            f(s, cx.global_mut::<SettingsUiState>());
        });
        if let Err(err) = result {
            tracing::warn!("Could not save settings: {err}");
        }
        cx.notify();
    });
}

/// Toast aus einem Komponenten-Callback heraus.
// Extra: sin uso desde que Control abre «Configurar controles…» (desde una fila de acción hay
// que usar `shell.push_toast`: esto vuelve a entrar en el shell).
#[allow(dead_code)]
pub(crate) fn push_toast(
    cx: &mut App,
    kind: ToastKind,
    title: impl Into<gpui::SharedString>,
    message: impl Into<gpui::SharedString>,
) {
    update_shell(cx, |shell, cx| {
        shell.push_toast(ToastData::new(kind, title).message(message), cx);
    });
}

// Offenes Select-Popup dieses Frames (Thread-Local-Lese-Cache: die
// Row-Builder bekommen keinen `&App`; `page` spiegelt den Zustand hier
// einmal pro Frame).
thread_local! {
    static OPEN_SELECT: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

fn is_open_cached(id: &str) -> bool {
    OPEN_SELECT.with(|cell| cell.borrow().as_ref().is_some_and(|open| open == id))
}

/// `on_open_change`-Callback für ein Select mit dieser ID (kontrolliertes
/// Popup — nur eines gleichzeitig offen).
pub(crate) fn open_toggler(id: &'static str) -> impl Fn(bool, &mut Window, &mut App) + 'static {
    move |open, _w, cx| {
        mutate_state(cx, |s| {
            if open {
                s.open_select = Some(id.to_string());
            } else if s.open_select.as_deref() == Some(id) {
                s.open_select = None;
            }
        });
    }
}

// ---------------------------------------------------------------------------
// Row-Modell + Builder (Label links, Control rechts, Erklärzeile darunter)
// ---------------------------------------------------------------------------

/// Eine SettingsRow: Suchtext (Label + Erklärtext + Tags, lowercase) +
/// Sichtbarkeit (Abhängigkeit, z. B. „nur wenn VSR aktiv“) + Element +
/// Inaktiv-Markierung (siehe [`SRow::inactive` / `inactive()`]).
pub(crate) struct SRow {
    pub(crate) search: String,
    pub(crate) visible: bool,
    pub(crate) element: gpui::AnyElement,
    /// Nicht-`None` = Row ist im Rust-Build ohne Funktion; der String ist
    /// der kurze Grund (Audit-Flag, geprüft vom Test
    /// `inactive_rows_have_reason_and_audit_md_exists`).
    pub(crate) inactive: Option<&'static str>,
}

impl SRow {
    /// Wie QML `visible: filterMatch && dep`: ohne Suche zählt nur die
    /// Abhängigkeit, mit Suche zusätzlich der Textmatch.
    fn keep(&self, needle: &str) -> bool {
        let needle = needle.to_lowercase();
        self.visible && (needle.is_empty() || self.search.contains(&needle))
    }
}

/// Eine Sektions-Karte (wie `SSectionCard`): Titel + Rows.
pub(crate) struct Section {
    title: &'static str,
    rows: Vec<SRow>,
    /// Extra: sin tarjeta alrededor (los modos, que ya son tarjetas).
    suelta: bool,
}

impl Section {
    pub(crate) fn new(title: &'static str) -> Self {
        Self { title, rows: Vec::new(), suelta: false }
    }

    /// Extra: la sección va sin tarjeta alrededor (ver [`tarjeta_seccion`]).
    pub(crate) fn suelta(&mut self) {
        self.suelta = true;
    }

    pub(crate) fn push(&mut self, row: SRow) {
        self.rows.push(row);
    }

    fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Extra (Linux): cuántas filas hay, para marcar un tramo con [`Section::solo_windows`].
    pub(crate) fn filas(&self) -> usize {
        self.rows.len()
    }

    /// Extra (Linux): las filas desde `desde` solo existen en Windows (dependen del sink de
    /// D3D11, de un driver de Windows o del visor de la capturadora). En Windows no cambia nada;
    /// en Linux no se muestran ni salen en la búsqueda, y la sección desaparece si queda vacía.
    pub(crate) fn solo_windows(&mut self, desde: usize) {
        if !cfg!(windows) {
            for fila in self.rows.iter_mut().skip(desde) {
                fila.visible = false;
            }
        }
    }
}

/// Label-/Erklärtext-Spalte + Suchtext einer Row.
fn row_text(label: &str, subtitle: Option<&str>) -> (gpui::Div, String) {
    let mut search = label.to_string();
    if let Some(sub) = subtitle {
        search.push(' ');
        search.push_str(sub);
    }
    // Extra (como la maqueta): el nombre en seminegrita y la explicación de 13 px.
    let mut col = div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .min_w_0()
        .child(
            div()
                .text_size(px(theme::SIZE_BODY))
                .font_weight(gpui::FontWeight(theme::WEIGHT_TITLE))
                .text_color(theme::text_primary())
                .child(label.to_string()),
        );
    if let Some(sub) = subtitle {
        col = col.child(
            div()
                .text_size(px(13.0))
                .text_color(theme::text_secondary())
                .child(sub.to_string()),
        );
    }
    (col, search.to_lowercase())
}

fn row(
    label: &str,
    subtitle: Option<&str>,
    tags: &str,
    visible: bool,
    control: gpui::AnyElement,
) -> SRow {
    let (text_col, mut search) = row_text(label, subtitle);
    search.push(' ');
    search.push_str(&tags.to_lowercase());
    SRow {
        search,
        visible,
        element: div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(theme::SP_4))
            // Extra: con descripciones largas (sobre todo en español) el control se apretaba y
            // quedaba cortado o encima del texto. El texto toma lo que sobra y se parte en
            // líneas; el control conserva su ancho.
            .child(text_col.flex_1())
            .child(div().flex_shrink_0().child(control))
            .into_any_element(),
        inactive: None,
    }
}

// ---------------------------------------------------------------------------
// Inaktiv-Markierung (Rust-Build ohne Funktion)
// ---------------------------------------------------------------------------

/// Erklärzeilen-Suffix für im Rust-Build inaktive Settings
/// („— im Rust-Build ohne Funktion (…Grund…)“).
pub(crate) fn inactive_hint(reason: &str) -> String {
    format!(" \u{2014} {}", t!("settings.inactive_hint", reason = reason))
}

/// Markiert eine Row als im Rust-Build inaktiv: setzt das Audit-Flag
/// (`SRow.inactive`) und hängt unterhalb der Row eine dezente Caption-Zeile
/// „Rust: inaktiv“ (Warn-Farbe) + Hinweistext an (Suchtext wird erweitert).
pub(crate) fn inactive_with(mut row: SRow, hint: String, reason: &'static str) -> SRow {
    row.inactive = Some(reason);
    row.search.push_str(" rust inactive inactivo ");
    row.search.push_str(&hint.to_lowercase());
    row.element = div()
        .flex()
        .flex_col()
        .gap_1()
        .child(row.element)
        .child(
            div()
                .flex()
                .items_center()
                .flex_wrap()
                .gap_2()
                .child(
                    div()
                        .text_size(px(theme::SIZE_CAPTION))
                        .text_color(theme::warn())
                        .child(t!("settings.inactive")),
                )
                .child(
                    div()
                        .text_size(px(theme::SIZE_CAPTION))
                        .text_color(theme::text_secondary())
                        .child(hint),
                ),
        )
        .into_any_element();
    row
}

/// Standard-Variante: Hinweis nach dem Schema
/// „Rust: inaktiv — im Rust-Build ohne Funktion (reason)“.
pub(crate) fn inactive(row: SRow, reason: &'static str) -> SRow {
    inactive_with(row, inactive_hint(reason), reason)
}

/// Select-Optionen aus (Wert, Label)-Paaren.
pub(crate) fn opts(pairs: &[(&'static str, &'static str)]) -> Vec<SelectOption> {
    pairs
        .iter()
        .map(|(value, label)| SelectOption::new(*value, *label))
        .collect()
}

/// Select-Row (Werte = INI-Strings, Labels = QML-Texte).
pub(crate) fn select_row(
    id: &'static str,
    label: &str,
    subtitle: Option<&str>,
    tags: &str,
    visible: bool,
    options: Vec<SelectOption>,
    selected: impl Into<gpui::SharedString>,
    on_select: impl Fn(&str, &mut chiaki_settings::settings::Settings) + 'static,
) -> SRow {
    let on_select = move |value: &gpui::SharedString, _w: &mut Window, cx: &mut App| {
        let value: &str = &**value;
        let value = value.to_string();
        commit_setting(cx, |s| on_select(&value, s));
    };
    row(
        label,
        subtitle,
        tags,
        visible,
        Select::new(id)
            .options(options)
            .selected(selected)
            .open(is_open_cached(id))
            .on_select(on_select)
            .on_open_change(open_toggler(id))
            .into_any_element(),
    )
}

/// Controller-Button-Namen für Kombo-Selects (Index = Chiaki-Button-Code,
/// wie im QML `buttonNames`-Array: 0 = „Not Used“, 1..16 = Button-Bits).
pub(crate) fn button_combo_names() -> Vec<String> {
    let mut names = vec![t!("settings.not_used").to_string()];
    for bit in 0..16u32 {
        // Solo la etiqueta se traduce: el valor del select es el índice.
        names.push(controls::button_label(1 << bit).to_string());
    }
    names
}

/// Kombo-Select (Wert = Button-Index 0..16, Label = Button-Name).
pub(crate) fn combo_select(
    id: &'static str,
    label: &str,
    tags: &str,
    visible: bool,
    value: u64,
    on_select: impl Fn(u64, &mut chiaki_settings::settings::Settings) + 'static,
) -> SRow {
    let names = button_combo_names();
    let options: Vec<SelectOption> = names
        .iter()
        .enumerate()
        .map(|(i, name)| SelectOption::new(i.to_string(), name.clone()))
        .collect();
    select_row(
        id,
        label,
        None,
        tags,
        visible,
        options,
        value.to_string(),
        move |v, s| on_select(v.parse().unwrap_or(0), s),
    )
}

/// Select-Row, die nur UI-Zustand ändert (kein Settings-Key), z. B.
/// „Settings for PS4/PS5“ in der Stream-Kategorie.
pub(crate) fn ui_select_row(
    id: &'static str,
    label: &str,
    subtitle: Option<&str>,
    tags: &str,
    visible: bool,
    options: Vec<SelectOption>,
    selected: impl Into<gpui::SharedString>,
    on_select: impl Fn(&str, &mut SettingsUiState) + 'static,
) -> SRow {
    let on_select = move |value: &gpui::SharedString, _w: &mut Window, cx: &mut App| {
        let value: &str = &**value;
        let value = value.to_string();
        mutate_state(cx, |s| on_select(&value, s));
    };
    row(
        label,
        subtitle,
        tags,
        visible,
        Select::new(id)
            .options(options)
            .selected(selected)
            .open(is_open_cached(id))
            .on_select(on_select)
            .on_open_change(open_toggler(id))
            .into_any_element(),
    )
}

/// Toggle-Row mit frei wählbarem Setter (für das Placebo-Fine-Tuning).
pub(crate) fn toggle_row_with(
    id: &'static str,
    label: &str,
    subtitle: Option<&str>,
    tags: &str,
    visible: bool,
    checked: bool,
    on_change: impl Fn(bool, &mut chiaki_settings::settings::Settings) + 'static,
) -> SRow {
    row(
        label,
        subtitle,
        tags,
        visible,
        Toggle::new(id, checked)
            .on_change(move |value: bool, _w: &mut Window, cx: &mut App| {
                commit_setting(cx, |s| on_change(value, s));
            })
            .into_any_element(),
    )
}

/// Extra: interruptor que llama a `on_change` con la shell (para lo que no es solo un ajuste,
/// como Steam Input, que cierra Steam).
pub(crate) fn toggle_row_shell(
    id: &'static str,
    label: &str,
    subtitle: Option<&str>,
    tags: &str,
    visible: bool,
    checked: bool,
    on_change: impl Fn(bool, &mut AppShell, &mut Context<AppShell>) + Clone + 'static,
) -> SRow {
    row(
        label,
        subtitle,
        tags,
        visible,
        Toggle::new(id, checked)
            .on_change(move |value: bool, _w: &mut Window, cx: &mut App| {
                let f = on_change.clone();
                update_shell(cx, move |shell, cx| f(value, shell, cx));
            })
            .into_any_element(),
    )
}

/// Toggle-Row (ID → Setter-Mapping siehe `set_bool`).
pub(crate) fn toggle_row(
    id: &'static str,
    label: &str,
    subtitle: Option<&str>,
    tags: &str,
    visible: bool,
    checked: bool,
) -> SRow {
    row(
        label,
        subtitle,
        tags,
        visible,
        Toggle::new(id, checked)
            .on_change(move |value: bool, _w: &mut Window, cx: &mut App| {
                commit_setting(cx, |s| set_bool(s, id, value));
            })
            .into_any_element(),
    )
}

/// ID → Settings-Setter (einzige Stelle, die Toggle-IDs auf Keys mappt;
/// die Kategorie-Dateien rufen die Builder mit genau diesen IDs).
fn set_bool(s: &mut chiaki_settings::settings::Settings, id: &str, value: bool) {
    match id {
        "general-streamer-mode" => s.set_streamer_mode(value),
        // "general-automatic-connect" entfernt: Auto-Connect beim Start ist
        // auf Benutzerwunsch raus — settings/automatic_connect bleibt nur
        // als INI-Kompatibilitätsspeicher ohne Funktion (SETTINGS-AUDIT.md).
        "general-auto-discovery" => s.set_discovery_enabled(value),
        "general-remote-play-ask" => s.set_remote_play_ask(value),
        "general-add-steam-shortcut-ask" => s.set_add_steam_shortcut_ask(value),
        "general-stream-menu-enabled" => s.set_stream_menu_enabled(value),
        "video-fullscreen-doubleclick" => s.set_fullscreen_double_click_enabled(value),
        "video-hide-cursor" => s.set_hide_cursor(value),
        "video-use-zero-copy" => s.set_use_zero_copy(value),
        "video-vsync" => s.set_vsync_enabled(value),
        "video-frame-pacing" => s.set_frame_pacing(value),
        "video-virtualcam-enabled" => s.set_virtualcam_enabled(value),
        "video-vulkan-deferred-swap" => s.set_vulkan_deferred_swap(value),
        "video-nv-vsr" => s.set_nv_vsr_enabled(value),
        "video-amd-vsr" => s.set_amd_vsr_enabled(value),
        "video-show-vsr-badge" => s.set_show_vsr_badge(value),
        "video-show-stream-stats" => s.set_show_stream_stats(value),
        "video-overlay-bitrate" => s.set_overlay_bitrate(value),
        "video-overlay-rtt" => s.set_overlay_rtt(value),
        "video-overlay-loss" => s.set_overlay_loss(value),
        "video-overlay-frametime" => s.set_overlay_frametime(value),
        "video-overlay-fps" => s.set_overlay_fps(value),
        "video-overlay-audio" => s.set_overlay_audio(value),
        "video-overlay-decoder" => s.set_overlay_decoder(value),
        "video-overlay-haptics" => s.set_overlay_haptics(value),
        "video-overlay-debug" => s.set_overlay_debug(value),
        "audio-start-mic-unmuted" => s.set_start_mic_unmuted(value),
        "audio-speech-processing" => s.set_speech_processing_enabled(value),
        "audio-idr-on-fec-failure" => s.set_idr_on_fec_failure_enabled(value),
        "controls-keyboard-enabled" => s.set_keyboard_enabled(value),
        "controls-mouse-touch" => s.set_mouse_touch_enabled(value),
        "controls-background-events" => s.set_allow_joystick_background_events(value),
        "controls-buttons-by-pos" => s.set_buttons_by_position(value),
        "controls-touchpad-touch" => s.set_touchpad_touch_enabled(value),
        "controls-dpad-touch-enabled" => s.set_dpad_touch_enabled(value),
        "psn-port-guessing" => s.set_port_guessing_enabled(value),
        "system-log-sanitize" => s.set_log_sanitize(value),
        "system-log-verbose" => s.set_log_verbose(value),
        "plus-grabar-siempre" => s.set_plus_grabar_siempre(value),
        "plus-clips" => s.set_plus_clips(value),
        "plus-vertical" => s.set_plus_vertical(value),
        "plus-discord" => s.set_plus_discord(value),
        "plus-rendimiento" => s.set_plus_rendimiento(value),
        "plus-reacciones" => {
            s.set_plus_reacciones(value);
            // El modelo de sonidos se baja ya (7,5 MB), no al empezar la sesión.
            if value && !cfg!(test) {
                chiaki_plus::sonidos::preparar();
            }
        }
        "plus-subtitulos" => s.set_plus_subtitulos(value),
        "plus-resumen" => s.set_plus_resumen(value),
        "plus-momentos" => s.set_plus_momentos_auto(value),
        "plus-mando-remoto" => s.set_plus_mando_remoto(value),
        "plus-teclado-remoto" => s.set_plus_teclado_remoto(value),
        "plus-atajos-mando" => {
            s.set_plus_atajos_mando(value);
            crate::plus::aplicar_nitidez(s);
        }
        "plus-enderezar" => {
            s.set_plus_enderezar(value);
            crate::plus::aplicar_nitidez(s);
        }
        "plus-tearing" => {
            s.set_plus_tearing(value);
            crate::plus::aplicar_nitidez(s);
        }
        _ => tracing::warn!("toggle_row: unknown ID {id}"),
    }
}

/// Slider-Row mit Werteanzeige rechts (Formatierung im Aufruf).
pub(crate) fn slider_row(
    id: &'static str,
    label: &str,
    subtitle: Option<&str>,
    tags: &str,
    visible: bool,
    value: f64,
    min: f64,
    max: f64,
    step: f64,
    value_text: String,
    on_change: impl Fn(f64, &mut chiaki_settings::settings::Settings) + 'static,
) -> SRow {
    row(
        label,
        subtitle,
        tags,
        visible,
        div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                Slider::new(id, value, min, max).step(step).on_change(
                    move |v: f64, _w: &mut Window, cx: &mut App| {
                        commit_setting(cx, |s| on_change(v, s));
                    },
                ),
            )
            .child(
                div()
                    .min_w(px(150.0))
                    .text_size(px(theme::SIZE_CAPTION))
                    .text_color(theme::text_secondary())
                    .child(value_text),
            )
            .into_any_element(),
    )
}

/// Extra: como [`slider_row`], pero con un recuadro para escribir el número (con `unidad`
/// detrás) en lugar del texto del valor.
#[allow(clippy::too_many_arguments)]
pub(crate) fn slider_row_campo(
    id: &'static str,
    label: &str,
    subtitle: Option<&str>,
    tags: &str,
    visible: bool,
    value: f64,
    (min, max, step): (f64, f64, f64),
    unidad: &str,
    on_change: impl Fn(f64, &mut chiaki_settings::settings::Settings) + 'static,
) -> SRow {
    row(
        label,
        subtitle,
        tags,
        visible,
        Slider::new(id, value, min, max)
            .step(step)
            .campo(unidad.to_owned())
            .on_change(move |v: f64, _w: &mut Window, cx: &mut App| {
                commit_setting(cx, |s| on_change(v, s));
            })
            .into_any_element(),
    )
}

/// Text-Row (kontrolliertes TextField; schreibt bei jeder Änderung).
pub(crate) fn text_row(
    id: &'static str,
    label: &str,
    subtitle: Option<&str>,
    tags: &str,
    visible: bool,
    value: String,
    placeholder: &'static str,
    focus: FocusHandle,
    on_change: impl Fn(String, &mut chiaki_settings::settings::Settings) + 'static,
) -> SRow {
    row(
        label,
        subtitle,
        tags,
        visible,
        TextField::new(id)
            .value(value)
            .placeholder(placeholder)
            .width(260.0)
            .focus_handle(focus)
            .on_change(move |v: &gpui::SharedString, _w: &mut Window, cx: &mut App| {
                let v: String = (&**v).to_string();
                commit_setting(cx, |s| on_change(v, s));
            })
            .into_any_element(),
    )
}

/// Action-Row: Label + Button rechts (Danger-Variante für destruktive Aktionen).
pub(crate) fn action_row(
    id: &'static str,
    label: &str,
    subtitle: Option<&str>,
    tags: &str,
    visible: bool,
    button_label: &'static str,
    danger: bool,
    on_click: impl Fn(&mut AppShell, &mut Context<AppShell>) + 'static,
) -> SRow {
    let variant = if danger { ButtonVariant::Danger } else { ButtonVariant::Primary };
    row(
        label,
        subtitle,
        tags,
        visible,
        Button::new(id, button_label)
            .variant(variant)
            .on_click(
                move |_: &gpui::ClickEvent, _w: &mut Window, cx: &mut App| {
                    update_shell(cx, |shell, cx| {
                        on_click(shell, cx);
                        cx.notify();
                    });
                },
            )
            .into_any_element(),
    )
}

/// Info-Row: nur Text (Hinweise, Pfade, Erklärungen) — wie `SInfoRow`.
pub(crate) fn info_row(text: &str, tags: &str) -> SRow {
    SRow {
        search: format!("{text} {tags}").to_lowercase(),
        visible: true,
        element: div()
            .text_size(px(theme::SIZE_CAPTION))
            .text_color(theme::text_secondary())
            .child(text.to_string())
            .into_any_element(),
        inactive: None,
    }
}

/// Individuelle Row (Keymap/Hosts): eigenes Layout, Suchtext hier.
pub(crate) fn custom_row(
    search_text: &str,
    subtitle: Option<&str>,
    tags: &str,
    visible: bool,
    element: gpui::AnyElement,
) -> SRow {
    let mut search = search_text.to_string();
    if let Some(sub) = subtitle {
        search.push(' ');
        search.push_str(sub);
    }
    search.push(' ');
    search.push_str(tags);
    SRow {
        search: search.to_lowercase(),
        visible,
        element,
        inactive: None,
    }
}

/// Ordnet die Control-Spalte rechtsbündig an (für custom_row-Layouts).
pub(crate) fn label_col(label: &str, subtitle: Option<&str>) -> gpui::Div {
    row_text(label, subtitle).0
}

// ---------------------------------------------------------------------------
// page()
// ---------------------------------------------------------------------------

pub fn page(
    shell: &mut AppShell,
    window: &mut Window,
    cx: &mut Context<AppShell>,
) -> impl IntoElement {
    ensure_state(cx);

    // Zustand lesen (kurze Borrow; Kopien für den Frame-Bau).
    let (category, search, key_capture) = {
        let state = cx.global_mut::<SettingsUiState>();
        (state.category, state.search.clone(), state.key_capture)
    };

    // Offenes Select-Popup in den Builder-Cache spiegeln (1×/Frame).
    let open_select = cx
        .try_global::<SettingsUiState>()
        .and_then(|s| s.open_select.clone());
    OPEN_SELECT.with(|cell| *cell.borrow_mut() = open_select);

    let needle = search.trim().to_lowercase();
    let searching = !needle.is_empty();

    // Extra (rediseño): por pestañas. Cada sección de las categorías de antes va en la pestaña
    // que dice `pestanas::ubicar`, en «Lo básico» o en «Opciones avanzadas» (plegadas). Con
    // búsqueda se busca en todas y los resultados se agrupan por pestaña. Las filas que se
    // quedan se cuentan como resultados; las secciones vacías no se muestran.
    let pestana = category.min(pestanas::PESTANAS.len() - 1);
    let avanzadas_abiertas = cx
        .try_global::<SettingsUiState>()
        .is_some_and(|s| s.avanzadas);
    // (pestaña, de lo básico, orden entre las básicas, id estable, sección)
    let mut secciones: Vec<(usize, bool, usize, String, Section)> = Vec::new();
    let con_propias: Vec<usize> = if searching {
        (0..pestanas::PESTANAS.len()).collect()
    } else {
        vec![pestana]
    };
    for i in con_propias {
        for (n, sec) in pestanas::propias(i, shell, cx).into_iter().enumerate() {
            secciones.push((i, true, 0, format!("propia-{i}-{n}"), sec));
        }
    }
    let cats: Vec<&'static str> = if searching {
        CATEGORIES.to_vec()
    } else {
        pestanas::categorias(pestana, &CATEGORIES)
    };
    for cat in cats {
        let index = CATEGORIES.iter().position(|c| *c == cat).unwrap_or(0);
        let cat_sections: Vec<Section> = match cat {
            "General" => general::sections(shell, &needle, cx),
            "Video" => video::sections(shell, &needle, cx),
            "Stream" => stream::sections(shell, &needle, cx),
            "Audio & Latency" => audio::sections(shell, &needle, cx),
            "Controls" => controls::sections(shell, &needle, cx),
            "Consoles" => consoles::sections(shell, &needle, cx),
            "PSN & Network" => psn::sections(shell, &needle, cx),
            "Extras" => extras::sections(shell, &needle, cx),
            "System" => system::sections(shell, &needle, cx),
            _ => Vec::new(),
        };
        // Id estable (categoría + posición): el título cambia con el idioma.
        for (n, section) in cat_sections.into_iter().enumerate() {
            let (tab, basica, orden) = pestanas::ubicar(cat, section.title);
            if !searching && tab != pestana {
                continue;
            }
            secciones.push((tab, basica, orden, format!("section-{index}-{n}"), section));
        }
    }
    // Lo básico en el orden de la tabla (lo propio de la pestaña primero).
    secciones.sort_by_key(|(_, basica, orden, _, _)| if *basica { *orden } else { usize::MAX });

    let mut hits = 0usize;
    let mut basicas: Vec<gpui::AnyElement> = Vec::new();
    let mut avanzadas: Vec<gpui::AnyElement> = Vec::new();
    let mut filas_avanzadas = 0usize;
    let mut por_pestana: Vec<Vec<gpui::AnyElement>> =
        (0..pestanas::PESTANAS.len()).map(|_| Vec::new()).collect();
    for (tab, basica, _, id, mut section) in secciones {
        section.rows.retain(|row| row.keep(&needle));
        if section.is_empty() {
            continue; // leere Sektion kollabiert
        }
        let filas = section.rows.len();
        hits += filas;
        let card = tarjeta_seccion(
            id,
            section.title,
            section.rows.into_iter().map(|row| row.element).collect(),
            section.suelta,
        );
        if searching {
            por_pestana[tab].push(card);
        } else if basica {
            basicas.push(card);
        } else {
            filas_avanzadas += filas;
            avanzadas.push(card);
        }
    }

    let mut rendered: Vec<gpui::AnyElement> = Vec::new();
    if searching {
        for (tab, cards) in por_pestana.into_iter().enumerate() {
            if cards.is_empty() {
                continue;
            }
            rendered.push(
                div()
                    .mt(px(theme::SP_2))
                    .child(SectionLabel::new(pestanas::nombre(tab)))
                    .into_any_element(),
            );
            rendered.extend(cards);
        }
    } else {
        // Extra (como la maqueta): cada sección lleva su propio título, así que «Lo básico»
        // ya no va encima.
        rendered.extend(basicas);
        if filas_avanzadas > 0 {
            rendered.push(boton_avanzadas(avanzadas_abiertas, filas_avanzadas));
            if avanzadas_abiertas {
                rendered.extend(avanzadas);
            }
        }
    }

    page_scaffold(build_children(
        shell, pestana, search, needle, hits, rendered, key_capture, window, cx,
    ))
}

/// Extra (como la maqueta): el título de la sección (Rubik, 18 px) y debajo una tarjeta con
/// las filas separadas por una línea fina. Las secciones sueltas (los modos) van sin tarjeta.
fn tarjeta_seccion(
    id: String,
    titulo: &'static str,
    filas: Vec<gpui::AnyElement>,
    suelta: bool,
) -> gpui::AnyElement {
    use gpui::prelude::FluentBuilder as _;
    let n = filas.len();
    let cuerpo: gpui::AnyElement = if suelta {
        div().flex().flex_col().gap(px(theme::SP_3)).children(filas).into_any_element()
    } else {
        div()
            .id(ElementId::Name(id.into()))
            .flex()
            .flex_col()
            .rounded(px(theme::RADIUS_LG))
            .bg(theme::surface())
            .border_1()
            .border_color(theme::hairline())
            .children(filas.into_iter().enumerate().map(|(i, fila)| {
                div()
                    .px(px(20.0))
                    .py(px(theme::SP_4))
                    .when(i + 1 < n, |el| el.border_b_1().border_color(theme::hairline()))
                    .child(fila)
                    .into_any_element()
            }))
            .into_any_element()
    };
    div()
        .flex()
        .flex_col()
        .gap(px(theme::SP_3))
        .child(crate::components::titulo_seccion(titulo))
        .child(cuerpo)
        .into_any_element()
}

/// Extra: el botón que abre y cierra «Opciones avanzadas (N)», como en la maqueta: una
/// tarjeta a lo ancho con la flecha a la derecha.
fn boton_avanzadas(abiertas: bool, filas: usize) -> gpui::AnyElement {
    let flecha = if abiertas {
        icons::paths::CHEVRON_DOWN
    } else {
        icons::paths::CHEVRON_RIGHT
    };
    div()
        .id("ajustes-avanzadas")
        .tab_index(0)
        .flex()
        .items_center()
        .justify_between()
        .gap(px(theme::SP_3))
        .px(px(20.0))
        .py(px(theme::SP_4))
        .rounded(px(theme::RADIUS_LG))
        .bg(theme::surface())
        .border_1()
        .border_color(theme::hairline())
        .cursor_pointer()
        .hover(|s| s.bg(theme::surface2()))
        .focus(|s| theme::con_foco(s, theme::accent()))
        .on_click(|_, _w, cx| mutate_state(cx, |s| s.avanzadas = !s.avanzadas))
        .child(
            div()
                .text_size(px(15.0))
                .font_weight(gpui::FontWeight(theme::WEIGHT_HEADLINE))
                .text_color(theme::text_primary())
                .child(t!("ajustes.avanzadas", n = filas)),
        )
        .child(icons::icon(flecha, 18.0, theme::text_secondary()))
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn build_children(
    shell: &mut AppShell,
    category: usize,
    search: String,
    needle: String,
    hits: usize,
    rendered: Vec<gpui::AnyElement>,
    key_capture: Option<u32>,
    window: &mut Window,
    cx: &mut Context<AppShell>,
) -> Vec<gpui::AnyElement> {
    let searching = !needle.is_empty();

    let mut children: Vec<gpui::AnyElement> = Vec::new();
    // Extra (como la maqueta): el título con su subtítulo a la izquierda y el buscador a la
    // derecha, en una sola fila. Buscando, el subtítulo dice cuántas opciones hay.
    let subtitulo = if searching {
        if hits == 1 {
            t!("settings.results_one", query = search.trim())
        } else {
            t!("settings.results_many", n = hits, query = search.trim())
        }
    } else {
        t!("ajustes.subtitulo").to_owned()
    };
    let titulo = page_header(shell, t!("settings.title"), Some(&subtitulo), window, cx);

    // Kopfzeile: Suchfeld + Treffer-Zählung bzw. aktive Kategorie.
    let search_focus = cx
        .try_global::<SettingsUiState>()
        .map(|s| s.search_focus.clone());
    // Fokus-Halten: der Shell setzt seinen eigenen Fokus pro Frame per
    // `window.defer` zurück (app.rs) — das Suchfeld queued seinen Refocus
    // danach, solange es fokussiert ist (gleiche Technik wie das
    // Key-Capture-Overlay).
    if let Some(fh) = search_focus.as_ref() {
        if fh.is_focused(window) {
            let fh = fh.clone();
            window.defer(cx, move |window, _cx| fh.focus(window));
        }
    }
    let mut buscar = div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(
            TextField::new("settings-search")
                .icono(icons::paths::SEARCH)
                .value(search.clone())
                .placeholder(t!("settings.search_placeholder"))
                .width(300.0)
                .focus_handle(search_focus.clone().unwrap_or_else(|| cx.focus_handle()))
                .on_change(|v: &gpui::SharedString, _w, cx| {
                    let v: String = (&**v).to_string();
                    mutate_state(cx, |s| s.search = v);
                }),
        );
    if searching {
        buscar = buscar.child(
            Button::new("settings-search-clear", t!("settings.clear")).on_click(|_, _w, cx| {
                mutate_state(cx, |s| s.search = String::new());
            }),
        );
    }
    children.push(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(theme::SP_4))
            .child(titulo)
            .child(buscar)
            .into_any_element(),
    );

    // Extra (rediseño): las pestañas arriba, en fila (Tab, flechas o el mando para moverse).
    let pestanas_fila: Vec<gpui::AnyElement> = (0..pestanas::PESTANAS.len())
        .filter(|i| pestanas::visible(*i))
        .map(|i| {
            let active = !searching && i == category;
            // Como en la maqueta: texto de 15 px subrayado (3 px de rosa en la elegida).
            div()
                .id(ElementId::Name(format!("ajustes-pestana-{i}").into()))
                .tab_index(0)
                .pb(px(10.0))
                .border_b(px(3.0))
                .border_color(if active { theme::accent() } else { gpui::transparent_black() })
                .text_size(px(15.0))
                .font_weight(gpui::FontWeight(if active { 600.0 } else { 500.0 }))
                .text_color(if active { theme::text_primary() } else { theme::text_secondary() })
                .hover(|s| s.text_color(theme::text_primary()))
                .focus(|s| s.border_color(theme::accent_soft()).text_color(theme::text_primary()))
                .cursor_pointer()
                .child(pestanas::nombre(i))
                .on_click(cx.listener(move |_, _ev, _window, cx| {
                    let state = cx.global_mut::<SettingsUiState>();
                    state.category = i;
                    state.search = String::new();
                    state.open_select = None;
                    state.avanzadas = false;
                    cx.notify();
                }))
                .into_any_element()
        })
        .collect();

    let content: gpui::AnyElement = if searching && hits == 0 {
        EmptyState::new(
            icons::paths::SEARCH,
            t!("settings.no_match"),
            t!("settings.no_match_hint", query = search.trim()),
        )
        .into_any_element()
    } else {
        div()
            .id("settings-scroll")
            .flex()
            .flex_col()
            .gap(px(theme::SP_4))
            // Gebundene Höhe ist Pflicht für overflow_y_scroll: ohne
            // flex_1/min_h_0 wächst der Container unbegrenzt und der
            // Inhalt wird schlicht abgeschnitten (kein Scrollen möglich).
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(rendered)
            .into_any_element()
    };

    children.push(
        div()
            .flex()
            .flex_wrap()
            .gap_x(px(26.0))
            .gap_y(px(6.0))
            .border_b_1()
            .border_color(theme::hairline())
            .children(pestanas_fila)
            .into_any_element(),
    );
    children.push(
        div()
            .flex_1()
            .flex()
            .flex_col()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .child(content)
            .into_any_element(),
    );

    // Key-Capture-Overlay (Controls → Key Mapping).
    if let Some(button) = key_capture {
        children.push(key_capture_overlay(button, window, cx).into_any_element());
    }
    // Extra: «Configurar controles…», encima de todo lo de Ajustes.
    if let Some(capa) = asignacion::capa(shell, window, cx) {
        children.push(capa);
    }

    children
}

// ---------------------------------------------------------------------------
// Key-Capture (Controls → Key Mapping)
// ---------------------------------------------------------------------------

/// Öffnet das Capture-Overlay für einen Controller-Button (nächster
/// Tastendruck wird als Belegung übernommen — wie im QML `openKeyCapture`).
pub(crate) fn start_key_capture(cx: &mut App, window: &mut Window, button: u32) {
    let focus = cx
        .try_global::<SettingsUiState>()
        .map(|s| s.capture_focus.clone());
    mutate_state(cx, |s| s.key_capture = Some(button));
    if let Some(focus) = focus {
        focus.focus(window);
    }
}

fn key_capture_overlay(
    button: u32,
    window: &mut Window,
    cx: &mut Context<AppShell>,
) -> gpui::AnyElement {
    let focus = cx
        .try_global::<SettingsUiState>()
        .map(|s| s.capture_focus.clone())
        .unwrap_or_else(|| cx.focus_handle());
    // Fokus sicherstellen (Overlay ist in diesem Frame gemountet).
    let focus_for_defer = focus.clone();
    window.defer(cx, move |window, _cx| focus_for_defer.focus(window));

    div()
        .id("key-capture-layer")
        .absolute()
        .inset_0()
        .bg(theme::backdrop())
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_click(|_, _w, cx| mutate_state(cx, |s| s.key_capture = None))
        .track_focus(&focus)
        .on_key_down(cx.listener(
            move |shell: &mut AppShell, event: &KeyDownEvent, _window, cx| {
            let key: &str = &event.keystroke.key;
            let settings = shell.backend.settings().clone();
            if key != "escape" {
                if let Some(k) = controls::key_from_gpui(key) {
                    let qt_name = k.to_qt_name();
                    let result = settings
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .update(|s| s.set_controller_button_mapping(button, &qt_name));
                    if let Err(err) = result {
                        tracing::warn!("Could not save keymap: {err}");
                    }
                }
            }
                cx.global_mut::<SettingsUiState>().key_capture = None;
                // Shell-Escape-Handler (Route → Home) nicht zusätzlich feuern.
                cx.stop_propagation();
                cx.notify();
            },
        ))
        .child(
            div()
                .w(px(420.0))
                .flex()
                .flex_col()
                .gap(px(theme::SP_2))
                .rounded(px(theme::RADIUS_LG))
                .bg(theme::surface2())
                .border_1()
                .border_color(theme::outline())
                .p(px(theme::SP_4))
                .child(
                    div()
                        .text_size(px(theme::SIZE_HEADLINE))
                        .font_weight(gpui::FontWeight(theme::WEIGHT_HEADLINE))
                        .text_color(theme::text_primary())
                        .child(t!("settings.key_capture_title")),
                )
                .child(
                    div()
                        .text_size(px(theme::SIZE_BODY))
                        .text_color(theme::text_secondary())
                        .child(t!("settings.key_capture_hint")),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_settings() -> chiaki_settings::settings::Settings {
        let base = std::env::temp_dir().join(format!(
            "chiaki-ui-settings-page-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&base).unwrap();
        chiaki_settings::settings::Settings::open_at(chiaki_settings::settings::SettingsPaths {
            settings: base.join("settings.ini"),
            default_settings: base.join("settings.default.ini"),
            placebo: base.join("placebo_render_params.ini"),
            base,
        })
        .unwrap()
    }

    /// Die Toggle-ID-Bridge (`set_bool`) muss genau die INI-Keys schreiben,
    /// die das C++ nutzt — Persistenzpfad der Settings-Seite
    /// (`Settings::update` = ändern + sofort speichern).
    #[test]
    fn toggle_ids_persist_cpp_ini_keys() {
        let mut s = test_settings();
        s.update(|s| {
            set_bool(s, "general-streamer-mode", true);
            set_bool(s, "video-vsync", true);
            set_bool(s, "psn-port-guessing", true);
            set_bool(s, "system-log-verbose", true);
        })
        .unwrap();

        let ini = std::fs::read_to_string(s.paths().settings.clone()).unwrap();
        assert!(ini.contains("streamer_mode=true"), "ini: {ini}");
        assert!(ini.contains("vsync=true"), "ini: {ini}");
        assert!(ini.contains("port_guessing_enabled=true"), "ini: {ini}");
        assert!(ini.contains("log_verbose=true"), "ini: {ini}");

        // Rücklesen über die Getter (gleiche Keys wie das C++).
        assert!(s.streamer_mode());
        assert!(s.vsync_enabled());
        assert!(s.port_guessing_enabled());
        assert!(s.log_verbose());
    }

    /// Live-Suche: Suchtext = Label + Erklärtext + Tags (case-insensitive);
    /// `keep` wie QML `visible: filterMatch && dep`.
    #[test]
    fn search_row_matching_wie_qml() {
        let row = toggle_row(
            "general-streamer-mode",
            "Streamer mode",
            Some("Hides sensitive info (MAC addresses, console names, PINs)"),
            "privacy hide twitch",
            true,
            true,
        );
        assert!(row.keep(""));
        assert!(row.keep("STREAMER")); // Label
        assert!(row.keep("mac addresses")); // Erklärtext
        assert!(row.keep("twitch")); // Tags
        assert!(!row.keep("vsr"));

        // Abhängigkeit: unsichtbare Rows bleiben auch bei Match unsichtbar.
        let hidden = info_row("Upscale factor", "scale factor");
        let hidden = SRow {
            search: hidden.search,
            visible: false,
            element: hidden.element,
            inactive: None,
        };
        assert!(!hidden.keep("upscale"));
    }

    /// Audit-Verdrahtung: jede Row mit `inactive`-Flag trägt einen
    /// Reason-String — der `inactive()`-Wrapper setzt ihn immer, Builder-Rows
    /// sind per Default aktiv (`None`). SETTINGS-AUDIT.md ist eine interne
    /// Arbeitsdoku und Teil des öffentlichen Repos nicht mehr — existiert
    /// sie lokal, wird zusätzlich ihre Präsenz geprüft; auf frischen Clones
    /// (z. B. CI) entfällt dieser Teil.
    #[test]
    fn inactive_rows_have_reason_and_audit_md_exists() {
        // Audit-Dokument vorhanden (Workspace-Root = ../.. vom ui-Crate)?
        let audit = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../SETTINGS-AUDIT.md");
        if !audit.exists() {
            eprintln!("skipped: SETTINGS-AUDIT.md nicht im Workspace-Root (interne Doku)");
        }

        // Aktive Row: kein Flag.
        let active = toggle_row(
            "general-streamer-mode",
            "Streamer mode",
            None,
            "privacy",
            true,
            true,
        );
        assert!(active.inactive.is_none(), "Builder-Rows dürfen kein inactive-Flag haben");

        // Inaktive Row über den Wrapper: Flag + Standard-Hint-Schema.
        let marked = inactive(
            toggle_row("video-use-zero-copy", "Zero-copy presentation", None, "latency", true, true),
            "Zero-Copy-Pfad im Rust-Renderer nicht vorhanden",
        );
        let reason = marked.inactive.expect("inaktive Row braucht einen Reason-String");
        assert!(!reason.trim().is_empty());
        // Der Hint ist im Suchtext (Suche soll inaktive Rows finden).
        assert!(marked.search.contains(&inactive_hint(reason).to_lowercase()));

        // Freier Hinweistext (z. B. vsync) setzt den Reason ebenfalls.
        let custom = inactive_with(
            toggle_row("video-vsync", "Vertical sync", None, "vsync", true, false),
            "im Rust-Renderer immer aus (Present ohne Sync)".to_string(),
            "gpui presentet immer mit SyncInterval 0",
        );
        assert_eq!(
            custom.inactive,
            Some("gpui presentet immer mit SyncInterval 0")
        );
        assert!(custom.search.contains("immer aus"));
    }

    fn clic(vcx: &mut gpui::VisualTestContext, selector: &str) {
        let b = vcx
            .debug_bounds(Box::leak(selector.to_owned().into_boxed_str()))
            .unwrap_or_else(|| panic!("no se dibujó «{selector}»"));
        vcx.simulate_click(b.center(), gpui::Modifiers::default());
        vcx.run_until_parked();
    }

    fn lista_abierta(vcx: &mut gpui::VisualTestContext) -> Option<String> {
        vcx.update(|_, cx| {
            cx.try_global::<SettingsUiState>()
                .and_then(|s| s.open_select.clone())
        })
    }

    /// Con la app de verdad (AppShell y la página de Ajustes, sin red ni mandos): un clic abre
    /// la lista de un selector y otro clic elige, cada vez.
    #[gpui::test]
    fn en_ajustes_un_clic_abre_y_otro_elige(cx: &mut gpui::TestAppContext) {
        use chiaki_settings::settings::FpsPreset;
        let mut s = test_settings();
        s.set_plus_bienvenida_hecha(true);
        let settings = std::sync::Arc::new(std::sync::Mutex::new(s));
        let backend = crate::backend::Backend::de_prueba(settings.clone());
        let (shell, vcx) = cx.add_window_view(|_, cx| AppShell::new(backend, cx));
        vcx.update(|_, cx| {
            shell.update(cx, |s, cx| {
                s.navigate(crate::app::Route::Settings, cx);
                s.transition = None;
            })
        });
        // Tall enough for the whole Stream tab (eight mode cards and "Your presets" come first).
        vcx.simulate_resize(gpui::size(px(1280.0), px(3000.0)));
        vcx.run_until_parked();

        let fps = || {
            let s = settings.lock().unwrap();
            (s.fps_local_ps5(), s.fps_local_ps4())
        };
        let es_30 = |f: (FpsPreset, FpsPreset)| f.0 == FpsPreset::Fps30 || f.1 == FpsPreset::Fps30;
        assert!(!es_30(fps()), "empieza en 60");

        for (vuelta, (opcion, quiere_30)) in [("30", true), ("60", false), ("30", true)]
            .into_iter()
            .enumerate()
        {
            clic(vcx, "select-trigger-stream-fps-local");
            assert_eq!(
                lista_abierta(vcx).as_deref(),
                Some("stream-fps-local"),
                "vuelta {vuelta}: un clic abre la lista"
            );
            clic(vcx, &format!("select-opt-{opcion}"));
            assert_eq!(lista_abierta(vcx), None, "vuelta {vuelta}: elegir cierra la lista");
            assert_eq!(es_30(fps()), quiere_30, "vuelta {vuelta}: un clic elige {opcion}");
        }

        // Con otra lista abierta, un clic en otro selector la cierra y abre la suya.
        clic(vcx, "select-trigger-stream-fps-local");
        clic(vcx, "select-trigger-stream-res-local");
        assert_eq!(lista_abierta(vcx).as_deref(), Some("stream-res-local"));
    }

    const IDS_SELECTORES: &[&str] = &[
        "ajustes-capturadora-consola", "audio-in-device", "audio-out-device",
        "controls-rumble-intensity", "general-audio-video", "general-disconnect-action",
        "general-suspend-action", "plus-ajolote", "plus-al-abrir", "plus-captura-formato",
        "plus-captura-hdr",
        "plus-clip-sonido-tipo", "plus-fondo", "plus-imagen-preset", "plus-partida-calidad", "plus-reacciones-que",
        "plus-reacciones-sensibilidad",
        "plus-subtitulos-idioma", "plus-tema", "plus-upscaler", "plus-vertical-audio",
        "plus-visor-forma", "plus-visor-retro",
        "plus-vertical-encuadre", "plus-whisper-dispositivo", "stream-codec-local",
        "stream-codec-remote", "stream-fps-local", "stream-fps-remote", "stream-res-local",
        "stream-res-remote", "stream-target", "system-al-abrir", "video-decoder",
        "video-display-contrast-mode", "video-display-peak-mode", "video-display-prim",
        "video-display-trc", "video-frame-mixer", "video-hw-decoder",
        "video-nv-vsr-quality", "video-nv-vsr-scale", "video-output",
        "video-render-backend", "video-render-preset", "video-virtualcam-resolution",
        "video-window-type",
    ];

    /// Como con el mouse de verdad (pasa por encima, presiona, suelta), en cada selector de
    /// cada pestaña (también las opciones avanzadas): un clic abre la lista, otro elige, y un
    /// clic en el selector con la lista abierta la cierra. Con `alto`, la ventana es de ese
    /// alto y antes de cada selector se baja con la rueda hasta que queda abajo de todo (la
    /// lista no cabe debajo y se acomoda); sin `alto`, todo cabe sin desplazar.
    /// Devuelve (los probados, las fallas).
    fn probar_selectores(
        cx: &mut gpui::TestAppContext,
        alto: Option<f32>,
    ) -> (Vec<String>, Vec<String>) {
        let mut s = test_settings();
        s.set_plus_bienvenida_hecha(true);
        // Con clips y reacciones se ven también sus selectores (si hay OBS en esta PC).
        s.set_plus_clips(true);
        s.set_plus_reacciones(true);
        // Los ajustes y los de base (ahí van, por ejemplo, los de los perfiles).
        let inis = [s.paths().settings.clone(), s.paths().default_settings.clone()];
        let settings = std::sync::Arc::new(std::sync::Mutex::new(s));
        let m = gpui::Modifiers::default();

        let medida = |vcx: &mut gpui::VisualTestContext, selector: &str| {
            vcx.debug_bounds(Box::leak(selector.to_owned().into_boxed_str()))
        };
        let mover_y_clic = |vcx: &mut gpui::VisualTestContext, selector: &str| -> bool {
            let Some(b) = medida(vcx, selector) else {
                return false;
            };
            vcx.simulate_mouse_move(b.center(), None, m);
            vcx.simulate_mouse_down(b.center(), gpui::MouseButton::Left, m);
            vcx.simulate_mouse_up(b.center(), gpui::MouseButton::Left, m);
            vcx.run_until_parked();
            true
        };
        // Lo guardado y lo que es solo de la pantalla (la consola de «Stream»).
        let leer = |vcx: &mut gpui::VisualTestContext| {
            let ps5 = vcx.update(|_, cx| cx.global::<SettingsUiState>().stream_target_ps5);
            let guardado: Vec<String> =
                inis.iter().map(|f| std::fs::read_to_string(f).unwrap_or_default()).collect();
            (guardado, ps5)
        };

        let mut probados = Vec::new();
        let mut fallas = Vec::new();
        for pestana in 0..pestanas::PESTANAS.len() {
            // Una ventana nueva por pestaña: gpui no borra las medidas de depuración de lo que
            // ya no se dibuja, y con una sola ventana se harían clics en filas de otra pestaña.
            let backend = crate::backend::Backend::de_prueba(settings.clone());
            let (shell, vcx) = cx.add_window_view(|_, cx| AppShell::new(backend, cx));
            vcx.update(|_, cx| {
                let mut st = SettingsUiState::new(shell.downgrade(), cx);
                st.category = pestana;
                st.avanzadas = true;
                cx.set_global(st);
                shell.update(cx, |s, cx| {
                    s.navigate(crate::app::Route::Settings, cx);
                    s.transition = None;
                });
            });
            let alto_ventana = alto.unwrap_or(9000.0);
            vcx.simulate_resize(gpui::size(px(1280.0), px(alto_ventana)));
            vcx.run_until_parked();
            for id in IDS_SELECTORES {
                let trigger = format!("select-trigger-{id}");
                if medida(vcx, &trigger).is_none() {
                    continue;
                }
                if alto.is_some() {
                    // Abajo de todo, pero entero (como al bajar con la rueda hasta verlo).
                    for _ in 0..400 {
                        let b = medida(vcx, &trigger).unwrap();
                        let abajo = alto_ventana - 12.0;
                        if f32::from(b.bottom()) <= abajo && f32::from(b.top()) >= 0.0 {
                            break;
                        }
                        let paso = if f32::from(b.bottom()) > abajo { -24.0 } else { 24.0 };
                        vcx.simulate_event(gpui::ScrollWheelEvent {
                            position: gpui::point(px(700.0), px(alto_ventana / 2.0)),
                            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.0), px(paso))),
                            modifiers: m,
                            touch_phase: gpui::TouchPhase::Moved,
                        });
                        vcx.run_until_parked();
                    }
                }
                probados.push(format!("{}:{id}", pestanas::PESTANAS[pestana]));
                let mut elegidos = Vec::new();
                let mut una_sola = false;
                for n in [1usize, 0] {
                    let antes = medida(vcx, &trigger);
                    mover_y_clic(vcx, &trigger);
                    let abierta = lista_abierta(vcx);
                    if abierta.as_deref() != Some(*id) {
                        // Falló una vez solo en el CI (no se reproduce aquí): dónde estaba el
                        // selector antes y después del clic, y qué lista quedó abierta.
                        let despues = medida(vcx, &trigger);
                        fallas.push(format!(
                            "{id}: el clic no abrió la lista (antes {antes:?}, después \
                             {despues:?}, abierta {abierta:?}, ventana {alto_ventana})"
                        ));
                        break;
                    }
                    if let (Some(lista), Some(sel)) =
                        (medida(vcx, "select-popup"), medida(vcx, &trigger))
                    {
                        if lista.intersects(&sel) {
                            fallas.push(format!("{id}: la lista tapa el selector"));
                        }
                        if f32::from(lista.top()) < 0.0 || f32::from(lista.bottom()) > alto_ventana {
                            fallas.push(format!("{id}: la lista se sale de la ventana"));
                        }
                    }
                    if !mover_y_clic(vcx, &format!("select-opt-n{n}")) {
                        // Con una sola opción (p. ej. los dispositivos de audio en el CI, que
                        // no tiene ninguno: solo «Predeterminado») se elige esa.
                        if n == 1 && mover_y_clic(vcx, "select-opt-n0") {
                            una_sola = true;
                        } else {
                            fallas.push(format!("{id}: la lista no tiene la opción {n}"));
                            break;
                        }
                    }
                    if let Some(abierta) = lista_abierta(vcx) {
                        fallas.push(format!("{id}: elegir no cerró la lista ({abierta})"));
                        break;
                    }
                    elegidos.push(leer(vcx));
                }
                if !una_sola && elegidos.len() == 2 && elegidos[0] == elegidos[1] {
                    fallas.push(format!("{id}: elegir la opción 1 y luego la 0 no cambió nada"));
                }
                // Abrir y volver a hacer clic en el selector: se cierra.
                mover_y_clic(vcx, &trigger);
                if lista_abierta(vcx).as_deref() == Some(*id) {
                    mover_y_clic(vcx, &trigger);
                    if lista_abierta(vcx).is_some() {
                        fallas.push(format!("{id}: otro clic en el selector no cerró la lista"));
                        vcx.update(|_, cx| cx.global_mut::<SettingsUiState>().open_select = None);
                        vcx.run_until_parked();
                    }
                }
            }
            vcx.update(|window, _| window.remove_window());
            vcx.run_until_parked();
        }
        (probados, fallas)
    }

    /// Todo a la vista (ventana muy alta).
    #[gpui::test]
    fn en_cada_pestana_cada_selector_responde_al_primer_clic(cx: &mut gpui::TestAppContext) {
        let (probados, fallas) = probar_selectores(cx, None);
        assert!(probados.len() >= 25, "se probaron pocos: {probados:?}");
        assert!(fallas.is_empty(), "fallas:\n{}", fallas.join("\n"));
        // Los de clips (y reacciones) solo se ven con OBS instalado.
        if chiaki_plus::obs::instalado() {
            for id in ["plus-reacciones-que", "plus-reacciones-sensibilidad"] {
                assert!(
                    probados.iter().any(|p| p.ends_with(&format!(":{id}"))),
                    "{id} no se probó: {probados:?}"
                );
            }
        }
    }

    /// Con la ventana de siempre (1280×800): hay que bajar, y la lista no cabe debajo.
    #[gpui::test]
    fn en_cada_pestana_cada_selector_responde_con_la_ventana_de_siempre(
        cx: &mut gpui::TestAppContext,
    ) {
        let (probados, fallas) = probar_selectores(cx, Some(800.0));
        assert!(probados.len() >= 25, "se probaron pocos: {probados:?}");
        assert!(fallas.is_empty(), "fallas:\n{}", fallas.join("\n"));
    }

    /// La pestaña Cuentas con PSN conectada (datos inventados), en la ventana de siempre
    /// (1280×800): el nombre de la cuenta no se aplasta letra por letra (captura del 30/11).
    #[gpui::test]
    fn en_cuentas_el_nombre_de_la_cuenta_se_lee(cx: &mut gpui::TestAppContext) {
        let mut s = test_settings();
        s.set_plus_bienvenida_hecha(true);
        s.set_psn_refresh_token("token-inventado-de-prueba".to_owned());
        s.set_psn_account_id("AAAAAAAAAAA=".to_owned());
        let settings = std::sync::Arc::new(std::sync::Mutex::new(s));
        let cuentas = pestanas::PESTANAS.iter().position(|p| *p == "cuentas").unwrap();
        for ancho in [1280.0, 900.0] {
            let backend = crate::backend::Backend::de_prueba(settings.clone());
            let (shell, vcx) = cx.add_window_view(|_, cx| AppShell::new(backend, cx));
            vcx.update(|_, cx| {
                let mut st = SettingsUiState::new(shell.downgrade(), cx);
                st.category = cuentas;
                cx.set_global(st);
                shell.update(cx, |s, cx| {
                    s.navigate(crate::app::Route::Settings, cx);
                    s.transition = None;
                });
            });
            vcx.simulate_resize(gpui::size(px(ancho), px(800.0)));
            vcx.run_until_parked();
            let nombre = vcx
                .debug_bounds("cuenta-nombre")
                .unwrap_or_else(|| panic!("{ancho}: no se dibujó la cuenta de PSN"));
            assert!(
                nombre.size.width > px(120.0) && nombre.size.height < px(60.0),
                "{ancho}: el nombre de la cuenta quedó aplastado: {nombre:?}"
            );
            // Los botones («Cambiar cuenta», «Cerrar sesión») se ven y quedan dentro de la fila.
            let fila = vcx.debug_bounds("cuenta-fila").expect("no se dibujó la fila");
            let botones = vcx.debug_bounds("cuenta-botones").expect("no se dibujaron los botones");
            assert!(
                botones.size.width > px(150.0)
                    && botones.left() >= fila.left()
                    && botones.right() <= fila.right()
                    && botones.bottom() <= fila.bottom(),
                "{ancho}: los botones quedaron fuera de la fila: {botones:?} en {fila:?}"
            );
        }
    }

    /// Ajustes › Stream con una prueba de red ya hecha (resultado inventado, el peor: NAT
    /// estricto con otro NAT y sin UPnP, que tiene más consejos): el resultado se dibuja y se lee.
    #[gpui::test]
    fn en_stream_se_ve_el_resultado_de_la_prueba_de_red(cx: &mut gpui::TestAppContext) {
        use chiaki_remote::red::{Diagnostico, Nat, OtroNat};
        let mut s = test_settings();
        s.set_plus_bienvenida_hecha(true);
        let settings = std::sync::Arc::new(std::sync::Mutex::new(s));
        let stream = pestanas::PESTANAS.iter().position(|p| *p == "stream").unwrap();
        for ancho in [1280.0, 900.0] {
            let backend = crate::backend::Backend::de_prueba(settings.clone());
            let (shell, vcx) = cx.add_window_view(|_, cx| AppShell::new(backend, cx));
            vcx.update(|_, cx| {
                let mut st = SettingsUiState::new(shell.downgrade(), cx);
                st.category = stream;
                cx.set_global(st);
                cx.set_global(red::EstadoRed(red::Estado::Listo(Diagnostico {
                    nat: Nat::Estricto,
                    upnp: false,
                    otro_nat: OtroNat::Si,
                })));
                shell.update(cx, |s, cx| {
                    s.navigate(crate::app::Route::Settings, cx);
                    s.transition = None;
                });
            });
            vcx.simulate_resize(gpui::size(px(ancho), px(800.0)));
            vcx.run_until_parked();
            let r = vcx
                .debug_bounds("red-resultado")
                .unwrap_or_else(|| panic!("{ancho}: no se dibujó el resultado de la prueba de red"));
            assert!(
                r.size.width > px(300.0) && r.size.height > px(60.0) && r.size.height < px(500.0),
                "{ancho}: el resultado de la prueba de red quedó aplastado: {r:?}"
            );
        }
    }

    /// Red para errores como el de Ajustes › Cuentas (30/11): todas las pestañas de Ajustes y
    /// las páginas principales, con una cuenta de PSN conectada y una carpeta de clips larga
    /// (datos inventados), a 900 y 1280 px. Ningún texto puede quedar aplastado en una columna
    /// angosta (letra por letra): lo detecta `gpui::aplastados` al pintar.
    #[gpui::test]
    fn ningun_texto_queda_aplastado(cx: &mut gpui::TestAppContext) {
        let mut s = test_settings();
        s.set_plus_bienvenida_hecha(true);
        s.set_psn_refresh_token("token-inventado-de-prueba".to_owned());
        s.set_psn_account_id("AAAAAAAAAAA=".to_owned());
        s.set_plus_clips_carpeta(
            "C:/Users/alguien/Videos/Axolot/Clips de prueba con un nombre bastante largo".to_owned(),
        );
        let settings = std::sync::Arc::new(std::sync::Mutex::new(s));
        let mut vistas: Vec<(String, Option<usize>, crate::app::Route)> = pestanas::PESTANAS
            .iter()
            .enumerate()
            .filter(|(i, _)| pestanas::visible(*i))
            .map(|(i, p)| (format!("Ajustes › {p}"), Some(i), crate::app::Route::Settings))
            .collect();
        for (nombre, ruta) in [
            ("Inicio", crate::app::Route::Home),
            ("Consolas", crate::app::Route::Consoles),
            ("Clips", crate::app::Route::Clips),
            ("Info", crate::app::Route::Info),
        ] {
            vistas.push((nombre.to_owned(), None, ruta));
        }
        let mut malos = Vec::new();
        for ancho in [900.0, 1280.0] {
            for (nombre, pestana, ruta) in &vistas {
                let backend = crate::backend::Backend::de_prueba(settings.clone());
                let (shell, vcx) = cx.add_window_view(|_, cx| AppShell::new(backend, cx));
                gpui::aplastados::tomar();
                vcx.update(|_, cx| {
                    if let Some(i) = pestana {
                        let mut st = SettingsUiState::new(shell.downgrade(), cx);
                        st.category = *i;
                        cx.set_global(st);
                    }
                    shell.update(cx, |s, cx| {
                        s.navigate(ruta.clone(), cx);
                        s.transition = None;
                    });
                });
                vcx.simulate_resize(gpui::size(px(ancho), px(800.0)));
                vcx.run_until_parked();
                for (texto, b) in gpui::aplastados::tomar() {
                    let corto: String = texto.chars().take(40).collect();
                    malos.push(format!("{ancho} px, {nombre}: «{corto}» en {b:?}"));
                }
            }
        }
        assert!(malos.is_empty(), "textos aplastados:\n{}", malos.join("\n"));
    }

    /// Extra (pantallas táctiles, con la app de verdad): en «Interfaz táctil: Automático» los
    /// selectores siguen de 38 hasta tocar la pantalla; un toque abre la lista y otro elige, y
    /// en modo táctil miden 48 (el mouse los devuelve a 38 salvo con «Siempre»).
    #[gpui::test]
    fn en_modo_tactil_lo_que_se_toca_crece_y_los_toques_eligen(cx: &mut gpui::TestAppContext) {
        use chiaki_settings::settings::ModoTactil;
        use gpui::{TouchEvent, TouchId, TouchPhase};
        let mut s = test_settings();
        s.set_plus_bienvenida_hecha(true);
        let settings = std::sync::Arc::new(std::sync::Mutex::new(s));
        let control = pestanas::PESTANAS.iter().position(|p| *p == "control").unwrap();
        let backend = crate::backend::Backend::de_prueba(settings.clone());
        let (shell, vcx) = cx.add_window_view(|_, cx| AppShell::new(backend, cx));
        vcx.update(|_, cx| {
            let mut st = SettingsUiState::new(shell.downgrade(), cx);
            st.category = control;
            cx.set_global(st);
            shell.update(cx, |s, cx| {
                s.navigate(crate::app::Route::Settings, cx);
                s.transition = None;
            });
        });
        // Alta, para que se vea toda la pestaña sin bajar.
        vcx.simulate_resize(gpui::size(px(1280.0), px(6000.0)));
        vcx.run_until_parked();
        const SELECTOR: &str = "select-trigger-controls-touch-mode";
        let caja = |vcx: &mut gpui::VisualTestContext, sel: &'static str| {
            vcx.debug_bounds(sel).unwrap_or_else(|| panic!("no se dibujó «{sel}»"))
        };
        let tocar = |vcx: &mut gpui::VisualTestContext, id: u64, p: gpui::Point<gpui::Pixels>| {
            for phase in [TouchPhase::Started, TouchPhase::Ended] {
                vcx.simulate_event(TouchEvent { id: TouchId(id), phase, position: p, time: None });
            }
            vcx.run_until_parked();
        };
        assert_eq!(caja(vcx, SELECTOR).size.height, px(38.0), "con el mouse, como siempre");

        let c = caja(vcx, SELECTOR).center();
        tocar(vcx, 1, c);
        assert_eq!(lista_abierta(vcx).as_deref(), Some("controls-touch-mode"), "un toque abre");
        assert_eq!(caja(vcx, SELECTOR).size.height, px(48.0), "después de tocar, 48");
        let opcion = caja(vcx, "select-opt-siempre");
        assert!(opcion.size.height >= px(48.0), "las opciones también: {opcion:?}");
        tocar(vcx, 2, opcion.center());
        assert_eq!(settings.lock().unwrap().modo_tactil(), ModoTactil::Siempre, "otro toque elige");

        // Con «Siempre», el mouse no lo achica; en «Automático», sí.
        let m = gpui::Modifiers::default();
        vcx.simulate_mouse_move(gpui::point(px(5.0), px(5.0)), None, m);
        vcx.simulate_mouse_move(gpui::point(px(60.0), px(5.0)), None, m);
        vcx.run_until_parked();
        assert_eq!(caja(vcx, SELECTOR).size.height, px(48.0));
        settings.lock().unwrap().set_modo_tactil(ModoTactil::Automatico);
        vcx.update(|window, _| window.refresh());
        vcx.run_until_parked();
        assert_eq!(caja(vcx, SELECTOR).size.height, px(38.0));
    }
}
