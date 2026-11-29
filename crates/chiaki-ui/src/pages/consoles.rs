//! Konsolen (ui-v2-spec §2.2): Grid aller Konsolen (Discovery + Manuell +
//! PSN-Remote), Filter-Chips (Alle / Bereit / Offline / PSN). Extra:
//! «Registrar» abre el asistente «Agregar consola» (`pages::agregar`, a pantalla completa).
//! Extra: también salen lo que no es una PlayStation de la red, como en Inicio: las Xbox de la
//! cuenta y la capturadora (con la consola que llega por ella, por ejemplo una PS3). Sus
//! tarjetas hacen lo mismo que el botón de Inicio: la capturadora abre el visor (no se
//! despierta ni se vincula) y la Xbox se juega o se enciende.
//!
//! Referenz: `qml2/pages/ConsolesPage.qml` — Chip-Logik auf den
//! Host-Feldern, Klick = Verbinden, Kontextmenü identisch zur Home-Seite
//! (geteilt über [`crate::pages::home`]).

use gpui::{
    div, px, Context, FontWeight, IntoElement, InteractiveElement as _, MouseButton,
    ParentElement as _, StatefulInteractiveElement as _, Styled, Window,
};

use chiaki_settings::hosts::{HostMac, ManualHost};

use crate::app::AppShell;
use crate::components::{
    Button, ButtonVariant, Card, EmptyState, StatusBadge, StatusKind, TextField, ToastData,
    ToastKind,
};
use crate::dispositivos::{Clase, Dispositivo};
use crate::icons;
use crate::pages::home::{console_entries, console_tile, ConsoleEntry};
use crate::pages::regist_wizard;
use crate::pages::{page_header, page_scaffold};
use crate::theme;
use chiaki_i18n::t;

/// Filter-Chips der Konsolen-Seite (Reihenfolge bindend, Spec §2.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsoleFilter {
    All,
    Ready,
    Offline,
    Psn,
}

impl ConsoleFilter {
    /// Chip-Reihenfolge (bindend).
    pub const ALL: [ConsoleFilter; 4] = [
        ConsoleFilter::All,
        ConsoleFilter::Ready,
        ConsoleFilter::Offline,
        ConsoleFilter::Psn,
    ];

    /// Label (bindend, Spec §2.2).
    pub fn label(self) -> &'static str {
        match self {
            ConsoleFilter::All => t!("consoles.filter_all"),
            ConsoleFilter::Ready => t!("consoles.filter_ready"),
            ConsoleFilter::Offline => t!("consoles.filter_offline"),
            ConsoleFilter::Psn => t!("consoles.filter_psn"),
        }
    }

    /// Port von `matchesFilter` (ConsolesPage.qml): „Bereit“ = Discovery
    /// ready, „Offline“ = alles andere, „PSN“ = reine PSN-Remote-Hosts.
    pub(crate) fn matches(self, entry: &ConsoleEntry) -> bool {
        match self {
            ConsoleFilter::All => true,
            ConsoleFilter::Ready => entry.status == StatusKind::Ready,
            ConsoleFilter::Offline => entry.status != StatusKind::Ready,
            ConsoleFilter::Psn => entry.psn,
        }
    }

    /// Extra: lo mismo para lo que no es una PlayStation de la red (la capturadora y las
    /// Xbox). Nada de eso es de PSN.
    pub(crate) fn admite(self, d: &Dispositivo) -> bool {
        match self {
            ConsoleFilter::All => true,
            ConsoleFilter::Ready => d.listo(),
            ConsoleFilter::Offline => !d.listo(),
            ConsoleFilter::Psn => false,
        }
    }
}

pub fn page(
    shell: &mut AppShell,
    window: &mut Window,
    cx: &mut Context<AppShell>,
) -> impl IntoElement {
    let filter = shell.regist_wizard.console_filter;
    let entries = console_entries(shell);
    let filtered: Vec<ConsoleEntry> = entries
        .iter()
        .filter(|entry| filter.matches(entry))
        .cloned()
        .collect();
    // Extra: la capturadora y las Xbox, después de las PlayStation (sus focos, también).
    let otros = crate::dispositivos::otros(shell, cx);
    let otros_filtrados: Vec<(usize, &Dispositivo)> = otros
        .iter()
        .enumerate()
        .filter(|(_, d)| filter.admite(d))
        .map(|(i, d)| (entries.len() + i, d))
        .collect();
    let focus_handles = shell
        .regist_wizard
        .sync_tile_focus(entries.len() + otros.len(), cx);
    let ui_focus = shell.regist_wizard.sync_ui_focus(2, cx);

    let mut children: Vec<gpui::AnyElement> = Vec::new();
    children.push(page_header(
        shell,
        t!("consoles.title"),
        Some(&t!(
            "consoles.visible",
            shown = filtered.len() + otros_filtrados.len(),
            total = entries.len() + otros.len()
        )),
        window,
        cx,
    ));

    // Kopfzeile: Filter-Chips links, Registrieren rechts.
    let chip_focus = ui_focus[0].clone();
    children.push(
        div()
            .flex()
            .items_center()
            .justify_between()
            .flex_wrap()
            .gap(px(theme::SP_4))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap_2()
                    .children(ConsoleFilter::ALL.iter().enumerate().map(|(i, chip)| {
                        filter_chip(i, *chip, *chip == filter, chip_focus.clone(), cx)
                    })),
            )
            .child(
                Button::new("consoles-regist", t!("consoles.register"))
                    .variant(ButtonVariant::Primary)
                    .focus_handle(ui_focus[1].clone())
                    .on_click(cx.listener(|shell, _ev, _window, cx| {
                        regist_wizard::open(shell, cx);
                    })),
            )
            .into_any_element(),
    );

    // Grid (240×140-Kacheln, Zeilenumbruch wie das QML-Flow-Layout).
    if filtered.is_empty() && otros_filtrados.is_empty() {
        children.push(
            Card::new("consoles-empty")
                .child(EmptyState::new(
                    icons::paths::SEARCH,
                    t!("consoles.empty_title"),
                    match filter {
                        ConsoleFilter::All => t!("consoles.empty_all"),
                        ConsoleFilter::Psn => t!("consoles.empty_psn"),
                        _ => t!("consoles.empty_filter"),
                    },
                ))
                .into_any_element(),
        );
    } else {
        children.push(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(theme::SP_4))
                .children(filtered.iter().enumerate().map(|(i, entry)| {
                    // Original-Index für den stabilen Kachel-/Fokus-Bezug
                    // (ConsolesPage.qml: „Original-Indizes in Chiaki.hosts“).
                    let orig = entries
                        .iter()
                        .position(|e| e.addr == entry.addr && e.name == entry.name)
                        .unwrap_or(i);
                    console_tile(orig, entry, focus_handles[orig].clone(), shell, cx)
                }))
                .children(otros_filtrados.iter().map(|&(i, d)| {
                    tarjeta_otro(i, d, focus_handles[i].clone(), shell, cx)
                }))
                .into_any_element(),
        );
    }

    // Manueller Host (C++: ManualHostLayer — die Adresse reicht; die
    // Verknüpfung mit einem registrierten Host macht der Registrierungs-
    // erfolg wie im C++ `QmlRegist::success`-Pfad). Header im ui-v3-Stil
    // (Icon + Titel + Beschreibung) wie „Quick Actions“ auf Home.
    children.push(
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icons::icon(icons::paths::NETWORK, 16.0, theme::accent_soft()))
                    .child(
                        div()
                            .text_size(px(theme::SIZE_TITLE))
                            .font_weight(FontWeight(theme::WEIGHT_TITLE))
                            .text_color(theme::text_primary())
                            .child(t!("consoles.manual_title")),
                    ),
            )
            .child(
                div()
                    .text_size(px(theme::SIZE_CAPTION))
                    .text_color(theme::text_secondary())
                    .child(t!("consoles.manual_desc")),
            )
            .into_any_element(),
    );
    children.push(
        Card::new("manual-host-card")
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .gap_3()
                    .child(manual_host_field(shell, window, cx)),
            )
            .into_any_element(),
    );

    page_scaffold(children)
}

/// Extra: la tarjeta de la capturadora o de una Xbox, del mismo tamaño que las de las
/// PlayStation. Clic = lo del botón de Inicio ([`Dispositivo::usar`]); clic derecho = sus
/// ajustes ([`Dispositivo::opciones`]).
fn tarjeta_otro(
    i: usize,
    d: &Dispositivo,
    focus: gpui::FocusHandle,
    shell: &mut AppShell,
    cx: &mut Context<AppShell>,
) -> gpui::AnyElement {
    let usar = d.clone();
    let opciones = d.clone();
    let (estado, texto_estado) = d.estado();
    let detalle = d.detalle(crate::plus::modo_streamer(&shell.backend));
    // La insignia: el modelo de la Xbox, o «Capturadora» / «HDMI» con su ícono.
    let insignia = match (&d.clase, d.tipo()) {
        (Clase::Xbox(_), Some(tipo)) => Some(crate::consola::insignia_consola(tipo)),
        (Clase::Captura(..), _) => d.modelo().map(insignia_captura),
        _ => None,
    };
    div()
        .w(px(290.0))
        .h(px(150.0))
        .flex_none()
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |shell, _ev, _window, cx| opciones.opciones(shell, cx)),
        )
        .child(
            div()
                .id(("tile", i))
                .flex()
                .items_center()
                .gap(px(theme::SP_4))
                .size_full()
                .p(px(theme::SP_4))
                .rounded(px(theme::RADIUS_LG))
                .bg(theme::surface())
                .border_1()
                .border_color(theme::hairline())
                .cursor_pointer()
                .hover(|s| s.bg(theme::surface2()))
                .track_focus(&focus)
                .focus(|s| s.border_2().border_color(theme::accent()))
                .on_click(cx.listener(move |shell, _ev, _window, cx| usar.usar(shell, cx)))
                .child(crate::pages::portada::dibujo(d, 78.0, 112.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .gap_1()
                                .child(StatusBadge::new(estado).label(texto_estado))
                                .children(insignia),
                        )
                        .child(
                            div()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_size(px(theme::SIZE_HEADLINE))
                                .font_weight(FontWeight(theme::WEIGHT_HEADLINE))
                                .text_color(theme::text_primary())
                                .child(d.nombre()),
                        )
                        .child(
                            div()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_size(px(theme::SIZE_CAPTION))
                                .text_color(theme::text_secondary())
                                .child(detalle),
                        ),
                ),
        )
        .into_any_element()
}

/// Extra: la insignia de la capturadora («Capturadora» o «HDMI»), como la de los modelos.
fn insignia_captura(texto: String) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_1()
        .px(px(theme::SP_2))
        .py(px(theme::SP_1))
        .rounded(px(theme::RADIUS_SM))
        .bg(theme::surface2())
        .border_1()
        .border_color(theme::hairline())
        .child(icons::icon(icons::paths::CAPTURA, 14.0, theme::accent_soft()))
        .child(
            div()
                .text_size(px(theme::SIZE_CAPTION))
                .font_weight(FontWeight(theme::WEIGHT_HEADLINE))
                .text_color(theme::text_primary())
                .child(texto),
        )
}

/// Filter-Chip (Optik wie FilterChip.qml: Akzent-Tönung wenn gewählt).
fn filter_chip(
    i: usize,
    filter: ConsoleFilter,
    selected: bool,
    focus: gpui::FocusHandle,
    cx: &mut Context<AppShell>,
) -> gpui::AnyElement {
    let (bg, border, fg) = if selected {
        (
            gpui::Hsla { a: 0.22, ..theme::accent() },
            gpui::Hsla { a: 0.6, ..theme::accent() },
            theme::text_primary(),
        )
    } else {
        (gpui::transparent_black(), theme::outline(), theme::text_secondary())
    };
    div()
        .id(("console-filter", i))
        .flex()
        .items_center()
        .justify_center()
        .px(px(theme::SP_3))
        .py(px(theme::SP_1))
        .rounded_full()
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_size(px(theme::SIZE_CAPTION))
        .font_weight(FontWeight(if selected {
            theme::WEIGHT_HEADLINE
        } else {
            theme::WEIGHT_CAPTION
        }))
        .text_color(fg)
        .cursor_pointer()
        .hover(|s| s.bg(theme::surface2()))
        .track_focus(&focus)
        .focus(|s| s.border_2().border_color(theme::accent()))
        .on_click(cx.listener(move |shell, _ev, _window, cx| {
            shell.regist_wizard.console_filter = filter;
            cx.notify();
        }))
        .child(filter.label().to_string())
        .into_any_element()
}

/// Manueller-Host-Eingabe + Hinzufügen-Button (kontrolliertes Feld über den
/// Seitenzustand, Fokus-Handle persistent in [`regist_wizard::WizardState`]).
fn manual_host_field(
    shell: &mut AppShell,
    window: &mut Window,
    cx: &mut Context<AppShell>,
) -> gpui::AnyElement {
    // Von Home angefordert (Schnellaktion): Feld nach dem Frame fokussieren.
    if shell.regist_wizard.manual_focus_pending {
        shell.regist_wizard.manual_focus_pending = false;
        let handle = shell.regist_wizard.manual_host_focus.clone();
        window.defer(cx, move |window, _cx| handle.focus(window));
    }

    let value = shell.regist_wizard.manual_host.clone();
    let focus = shell.regist_wizard.manual_host_focus.clone();
    let weak = cx.entity().downgrade();

    div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            TextField::new("manual-host-field")
                .value(value)
                .placeholder(t!("consoles.manual_placeholder"))
                .width(260.0)
                .focus_handle(focus)
                .on_change(move |v, _window, cx| {
                    let v = v.to_string();
                    let _ = weak.update(cx, |shell, _cx| shell.regist_wizard.manual_host = v);
                }),
        )
        .child(
            Button::new("manual-host-add", t!("consoles.manual_add")).on_click(cx.listener(
                |shell, _ev, _window, cx| add_manual_host(shell, cx),
            )),
        )
        .into_any_element()
}

/// Port von `QmlBackend::addManualHost` (unregistriert): ManualHost anlegen.
fn add_manual_host(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    let addr = shell.regist_wizard.manual_host.trim().to_string();
    if addr.is_empty() {
        shell.push_toast(
            ToastData::new(ToastKind::Warn, t!("consoles.no_address"))
                .message(t!("consoles.no_address_desc")),
            cx,
        );
        return;
    }
    let saved = shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .update(|s| {
            s.set_manual_host(ManualHost::new(-1, addr.clone(), false, HostMac::default()));
        });
    match saved {
        Ok(_) => {
            shell.regist_wizard.manual_host.clear();
            shell.push_toast(
                ToastData::new(ToastKind::Success, t!("consoles.manual_added")).message(addr),
                cx,
            );
        }
        Err(err) => {
            shell.push_toast(
                ToastData::new(ToastKind::Danger, t!("consoles.save_failed"))
                    .message(err.to_string()),
                cx,
            );
        }
    }
}
