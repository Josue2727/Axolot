//! Extra: la página de Inicio ahora está en `pages::portada`; aquí queda lo compartido con
//! Consolas: el modelo de consola, las acciones (conectar, despertar, menú) y la tarjeta.
//!
//! Home (ui-v2-spec §2.1): Hero-Karte der zuletzt verbundenen Konsole,
//! Reihe „Deine Konsolen“ (240×140-Kacheln mit Kontextmenü), Schnellaktionen
//! und Erststart-Leerzustand (Willkommens-Fluss).
//!
//! Referenz: `qml2/pages/HomePage.qml` + `QmlBackend::hosts()` (C++). Der
//! Host-Mix (Discovery + Manuell, versteckte Hosts raus, Registrierungs-
//! Abgleich über die MAC aus `host_id`) ist 1:1 wie im C++ aufgebaut; das
//! Modell ([`ConsoleEntry`]) und die Aktionen werden mit der Konsolen-Seite
//! geteilt (Spec §2.2: identisches Kontextmenü).
//!
//! Abweichung Hero (wie im QML dokumentiert): „zuletzt verbunden“ gibt es
//! nicht in der Settings-API — Proxy ist `settings/auto_connect_mac`
//! (`auto_connect_host()`), sonst der erste Host. Bei genau EINER Konsole
//! versteckt der Hero sich (keine Doppelanzeige), die Kachel ist der
//! einzige Einstieg.

use gpui::{
    div, px, Context, FocusHandle, FontWeight, IntoElement, InteractiveElement as _, MouseButton,
    ParentElement as _, StatefulInteractiveElement as _, Styled,
};

use chiaki_settings::hosts::{HostMac, ManualHost, RegisteredHost};

use crate::app::{AppShell, Route};
use crate::backend::HostId;
use crate::components::{
    ButtonVariant, Dialog, DialogButton, StatusBadge,
    StatusKind, ToastData, ToastKind,
};
use crate::icons;
use crate::theme;
use chiaki_i18n::t;

// ---------------------------------------------------------------------------
// Geteiltes Konsolen-Modell (Home + Konsolen — Spec §2.1/§2.2)
// ---------------------------------------------------------------------------

/// Eine Konsole für die UI — Port des `QVariantMap` aus `QmlBackend::hosts()`.
#[derive(Debug, Clone)]
pub(crate) struct ConsoleEntry {
    pub name: String,
    /// IP/Host (leer bei reinen PSN-Remote-Hosts).
    pub addr: String,
    pub ps5: bool,
    /// Reiner PSN-Remote-Host — Klick startet den Holepunch-PSN-Flow.
    pub psn: bool,
    /// DUID des PSN-Remote-Hosts (nur bei `psn == true`).
    pub duid: Option<String>,
    pub status: StatusKind,
    pub status_label: &'static str,
    /// Laufende App (Discovery `running_app_name`).
    pub running_app: Option<String>,
    /// MAC (aus Discovery `host_id` oder der Registry) — Schlüssel für
    /// Aufwachen/Verstecken/Löschen wie im C++ (`HostMAC`).
    pub mac: Option<[u8; 6]>,
    pub registered: Option<RegisteredHost>,
    pub manual: Option<ManualHost>,
}

impl ConsoleEntry {
    /// Extra: el modelo (PS5 o PS4), si se sabe. Una IP agregada a mano que todavía no está
    /// registrada no lo dice (`ps5` queda en `false` sin saberlo).
    pub(crate) fn tipo(&self) -> Option<crate::consola::TipoConsola> {
        (self.manual.is_none() || self.registered.is_some())
            .then(|| crate::consola::TipoConsola::playstation(self.ps5))
    }
}

/// Port von `QByteArray::fromHex` + `DiscoveryHost::GetHostMAC`:
/// Hex-Zeichen sammeln (Nicht-Hex übersprungen), exakt 6 Bytes → MAC.
pub(crate) fn mac_from_host_id(host_id: &str) -> Option<[u8; 6]> {
    let mut bytes = Vec::with_capacity(6);
    let mut nibble = None;
    for c in host_id.bytes() {
        let v = match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            b'A'..=b'F' => c - b'A' + 10,
            _ => continue,
        };
        match nibble.take() {
            None => nibble = Some(v << 4),
            Some(hi) => bytes.push(hi | v),
        }
    }
    <[u8; 6]>::try_from(bytes).ok()
}

/// Host-Mix wie `QmlBackend::hosts()`: Discovery-Hosts (versteckte raus,
/// MAC-Abgleich mit der Registry) + manuelle Hosts (ohne Discovery-Dublette)
/// + PSN-Remote-Hosts (nur solche, die nicht lokal entdeckt wurden — C++:
/// "Only list PSN remote hosts that aren't discovered locally").
pub(crate) fn console_entries(shell: &AppShell) -> Vec<ConsoleEntry> {
    let settings = shell.backend.settings().lock().unwrap_or_else(|e| e.into_inner());
    let mut out: Vec<ConsoleEntry> = Vec::new();

    for host in shell.backend.discovery().hosts() {
        let addr = host.host_addr.clone();
        let name = host
            .host_name
            .clone()
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| addr.clone());
        let mac = host.host_id.as_deref().and_then(mac_from_host_id);
        let registered = mac
            .as_ref()
            .and_then(|m| settings.registered_host(HostMac::new(*m)))
            .cloned();
        // C++: `display = !hidden` — versteckte Konsolen zeigen wir nicht
        // (das C++-Auto-Unhide für registrierte Hosts ist ein Settings-
        // Nebeneffekt, den wir bewusst nicht nachbauen).
        let hidden = mac
            .as_ref()
            .map(|m| settings.hidden_host_hidden(HostMac::new(*m)))
            .unwrap_or(false);
        if hidden {
            continue;
        }
        let (status, status_label) = match host.state {
            chiaki_core::discovery::DiscoveryHostState::Ready => (StatusKind::Ready, t!("common.status.ready")),
            chiaki_core::discovery::DiscoveryHostState::Standby => (StatusKind::Standby, t!("common.status.standby")),
            chiaki_core::discovery::DiscoveryHostState::Unknown => {
                if registered.is_some() {
                    (StatusKind::Offline, t!("common.status.offline"))
                } else {
                    (StatusKind::Unregistered, t!("common.status.unregistered"))
                }
            }
        };
        out.push(ConsoleEntry {
            name,
            addr,
            ps5: host.is_ps5(),
            psn: false,
            duid: None,
            status,
            status_label,
            running_app: host.running_app_name.clone().filter(|a| !a.is_empty()),
            mac,
            registered,
            manual: None,
        });
    }

    // Manuelle Hosts — bereits entdeckte überspringen (C++: `display = false`
    // für `discovered_manual_hosts`, keine Dubletten im Grid).
    for manual in settings.manual_hosts().iter().map(|m| (*m).clone()) {
        if out.iter().any(|e| e.addr == manual.host) {
            continue;
        }
        let registered = manual
            .registered
            .then(|| settings.registered_host(manual.registered_mac))
            .flatten()
            .cloned();
        let name = registered
            .as_ref()
            .map(|r| r.server_nickname.clone())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| manual.host.clone());
        let (status, status_label) = if registered.is_some() {
            (StatusKind::Offline, t!("common.status.offline"))
        } else {
            (StatusKind::Unregistered, t!("common.status.unregistered"))
        };
        out.push(ConsoleEntry {
            name,
            addr: manual.host.clone(),
            ps5: registered.as_ref().map(|r| r.target.is_ps5()).unwrap_or(false),
            psn: false,
            duid: None,
            status,
            status_label,
            running_app: None,
            mac: registered.as_ref().map(|r| *r.server_mac.mac()),
            registered,
            manual: Some(manual),
        });
    }

    // PSN-Remote-Hosts aus der PSN-Geräteliste (C++ updatePsnHostsThread →
    // hosts(): nur PSN-Hosts, die nicht lokal entdeckt wurden; Klick startet
    // den Holepunch-Connect-Flow).
    let discovered_names: Vec<String> = out.iter().map(|e| e.name.clone()).collect();
    for device in shell.backend.psn().devices() {
        if discovered_names.iter().any(|n| *n == device.nickname) {
            continue;
        }
        let (status, status_label) = if device.remoteplay_enabled {
            (StatusKind::Ready, t!("common.status.ready"))
        } else {
            (StatusKind::Offline, t!("home.remote_play_off"))
        };
        out.push(ConsoleEntry {
            name: device.nickname,
            addr: String::new(),
            ps5: device.ps5,
            psn: true,
            duid: Some(device.duid),
            status,
            status_label,
            running_app: None,
            mac: None,
            registered: None,
            manual: None,
        });
    }

    out
}

// ---------------------------------------------------------------------------
// Geteilte Aktionen (Verbinden / Aufwachen / Kontextmenü)
// ---------------------------------------------------------------------------

fn toast(kind: ToastKind, title: &str, message: impl Into<gpui::SharedString>) -> ToastData {
    ToastData::new(kind, title.to_string()).message(message)
}

/// Konsole aufwecken — Port des Wake-Flows (`QmlBackend::wakeUpHost` →
/// `DiscoveryManager::SendWakeup` → `chiaki_discovery_wakeup`): der
/// RP-Regist-Key des registrierten Hosts wird als Discovery-Wakeup-
/// Paket an die Konsole geschichtet (`discovery().wake()`).
pub(crate) fn wake_entry(shell: &mut AppShell, entry: &ConsoleEntry, cx: &mut Context<AppShell>) {
    let Some(registered) = entry.registered.as_ref() else {
        shell.push_toast(
            toast(ToastKind::Warn, t!("common.status.unregistered"), t!("home.connect.not_registered_wake")),
            cx,
        );
        return;
    };
    if entry.addr.is_empty() {
        shell.push_toast(toast(ToastKind::Warn, t!("home.connect.no_address"), t!("home.connect.no_address_desc")), cx);
        return;
    }
    match shell
        .backend
        .discovery()
        .wake(&entry.addr, &registered.rp_regist_key, entry.ps5)
    {
        Ok(()) => shell.push_toast(
            toast(
                ToastKind::Success,
                t!("home.connect.wake_sent"),
                t!("home.connect.wake_sent_desc", name = entry.name),
            ),
            cx,
        ),
        Err(err) => shell.push_toast(
            toast(ToastKind::Danger, t!("home.connect.wake_failed"), err.to_string()),
            cx,
        ),
    }
}

/// Verbinden — Port von `connectHost`/`startSession`: PSN-Remote-Kacheln
/// starten den Holepunch-Flow (`build_psn_connect_request` prüft Token/
/// Account-ID und liefert saubere Fehlermeldungen, wenn keine PSN-Anmeldung
/// vorliegt — der erwartete Smoke-Pfad ohne echten PSN-Account), sonst
/// ConnectRequest aus dem registrierten Host (+ ggf. manuellem Host-Eintrag)
/// bauen, Session non-blocking starten und auf die Stream-Ansicht wechseln.
pub(crate) fn connect_entry(shell: &mut AppShell, entry: &ConsoleEntry, cx: &mut Context<AppShell>) {
    // Extra: la última sesión para Inicio y «Al abrir → última consola».
    crate::pages::inicio::recordar_sesion(shell, entry);
    // PSN-Remote-Host (C++ connectToHost-PSN-Zweig): Token-Check + Request.
    if entry.psn {
        let Some(duid) = entry.duid.clone() else {
            shell.push_toast(
                toast(ToastKind::Warn, t!("home.connect.not_psn"), t!("home.connect.no_duid")),
                cx,
            );
            return;
        };
        // Vorab-Check (Token + Account-ID) — der Request selbst wird in der
        // Stream-Ansicht gebaut (genau EIN Session-Start, siehe unten).
        let check = {
            let settings = shell
                .backend
                .settings()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            crate::backend::psn::build_psn_connect_request(&settings, &duid, entry.ps5)
        };
        match check {
            Ok(_) => {
                // Vorab-Check bestanden (Token + Account-ID): nur navigieren —
                // den Session-Start übernimmt die Stream-Ansicht (resolve_request
                // baut dort den Request mit der Holepunch-Session; genau EIN
                // Start, sonst würde die PSN-Session auf dem Server doppelt
                // angelegt). Geräteliste parallel still auffrischen.
                let settings = shell.backend.settings().clone();
                shell
                    .backend
                    .psn()
                    .list_devices(settings, shell.backend.event_sender(), true);
                shell.push_toast(
                    toast(
                        ToastKind::Info,
                        t!("home.connect.psn_connecting"),
                        t!(
                            "home.connect.psn_connecting_desc",
                            name = entry.name,
                            model = if entry.ps5 { "PS5" } else { "PS4" }
                        ),
                    ),
                    cx,
                );
                shell.navigate(Route::Stream(HostId::Psn { duid }), cx);
            }
            Err(err) => {
                // Erwarteter Smoke-Fall: keine PSN-Anmeldung/Account-ID —
                // saubere Meldung, kein Navigate, kein Session-Start.
                shell.push_toast(toast(ToastKind::Warn, t!("home.connect.psn_not_possible"), err), cx);
            }
        }
        return;
    }
    if entry.registered.is_none() {
        shell.push_toast(
            toast(
                ToastKind::Warn,
                t!("common.status.unregistered"),
                t!("home.connect.not_registered_desc"),
            ),
            cx,
        );
        return;
    }
    if entry.addr.is_empty() {
        shell.push_toast(
            toast(ToastKind::Warn, t!("home.connect.no_address"), t!("home.connect.no_address_desc")),
            cx,
        );
        return;
    }
    // Standby: erst aufwecken (wie das C++ im Session-Start; unser Session-
    // Layer hat den Wake noch nicht integriert — deshalb hier explizit).
    if entry.status == StatusKind::Standby {
        wake_entry(shell, entry, cx);
        return;
    }
    // Virtual-Cam-Popup (settings/virtualcam_enabled): statt direkt zu
    // verbinden fragt ein Dialog, wie gestartet werden soll — normaler
    // Stream im Fenster oder fensterloser Headless-Feed in die virtuelle
    // Kamera (User-Vorgabe HANDOFF §8).
    let vcam_popup = {
        let settings = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        settings.virtualcam_enabled()
    };
    if vcam_popup {
        open_vcam_choice(shell, entry, cx);
        return;
    }
    connect_normal(shell, entry, cx);
}

/// Normaler LAN-Stream (Fenster-Modus): NUR navigieren — den Session-Start
/// besitzt die Stream-Ansicht allein (resolve_request + connect_started-
/// Guard). Ein connect() hier würde (a) den UI-Thread blockieren und (b)
/// einen ZWEITEN Start neben dem der Stream-Ansicht erzeugen (zwei
/// Sessions konkurrieren um die Konsole).
fn connect_normal(shell: &mut AppShell, entry: &ConsoleEntry, cx: &mut Context<AppShell>) {
    let host_id = match (entry.registered.as_ref(), entry.manual.as_ref(), entry.duid.as_ref()) {
        (Some(registered), _, _) => HostId::Registered { mac: *registered.server_mac.mac() },
        (_, Some(manual), _) => HostId::Manual { id: manual.id },
        (_, _, Some(duid)) => HostId::Psn { duid: duid.clone() },
        _ => {
            shell.push_toast(
                toast(ToastKind::Warn, t!("home.connect.not_connected"), t!("home.connect.not_connected_desc")),
                cx,
            );
            return;
        }
    };
    let direccion =
        crate::plus::direccion_visible(crate::plus::modo_streamer(&shell.backend), &entry.addr);
    shell.push_toast(
        toast(
            ToastKind::Info,
            t!("home.connect.connecting"),
            t!("home.connect.connecting_desc", name = entry.name, address = direccion),
        ),
        cx,
    );
    shell.navigate(Route::Stream(host_id), cx);
}

/// Virtual-Cam-Auswahl (settings/virtualcam_enabled an + Kachel-Klick):
/// Dialog „Normal streamen / Headless-Feed starten (/ stoppen)“. Der
/// Headless-Feed läuft als detachierter Prozess weiter, das Chiaki-Fenster
/// bleibt offen und kann ihn über diesen Dialog bzw. die Settings stoppen.
fn open_vcam_choice(shell: &mut AppShell, entry: &ConsoleEntry, cx: &mut Context<AppShell>) {
    let weak = cx.entity().downgrade();
    let running = chiaki_virtualcam::is_running();
    let body = if running {
        t!("home.vcam.running", name = entry.name)
    } else {
        t!("home.vcam.how", name = entry.name)
    };
    let entry_normal = entry.clone();
    let mut dialog = Dialog::new("vcam-choice", t!("home.vcam.title"), body).button(
        DialogButton::new(t!("home.vcam.stream_normally"), ButtonVariant::Primary).action(move |_window, cx| {
            let _ = weak.update(cx, |shell, cx| connect_normal(shell, &entry_normal, cx));
        }),
    );
    let weak_stop = cx.entity().downgrade();
    let entry_start = entry.clone();
    if running {
        dialog = dialog.button(
            DialogButton::new(t!("home.vcam.stop"), ButtonVariant::Danger).action(
                move |_window, cx| {
                    let _ = weak_stop.update(cx, |shell, cx| {
                        if crate::backend::vcam::stop_headless() {
                            shell.push_toast(
                                crate::components::ToastData::new(
                                    crate::components::ToastKind::Info,
                                    t!("home.vcam.feed"),
                                )
                                .message(t!("home.vcam.stop_sent")),
                                cx,
                            );
                        } else {
                            shell.push_toast(
                                crate::components::ToastData::new(
                                    crate::components::ToastKind::Warn,
                                    t!("home.vcam.feed"),
                                )
                                .message(t!("home.vcam.not_running")),
                                cx,
                            );
                        }
                    });
                },
            ),
        );
    } else {
        dialog = dialog.button(
            DialogButton::new(t!("home.vcam.start"), ButtonVariant::Ghost).action(
                move |_window, cx| {
                    let _ = weak_stop.update(cx, |shell, cx| {
                        match crate::backend::vcam::start_headless_now_with_addr(
                            &shell.backend,
                            &entry_start.addr,
                        ) {
                            Ok(pid) => shell.push_toast(
                                crate::components::ToastData::new(
                                    crate::components::ToastKind::Success,
                                    t!("home.vcam.started"),
                                )
                                .message(t!("home.vcam.started_desc", pid = pid)),
                                cx,
                            ),
                            Err(err) => shell.push_toast(
                                crate::components::ToastData::new(
                                    crate::components::ToastKind::Warn,
                                    t!("home.vcam.feed"),
                                )
                                .message(err),
                                cx,
                            ),
                        }
                    });
                },
            ),
        );
    }
    let dialog = dialog.button(DialogButton::new(t!("common.cancel"), ButtonVariant::Ghost));
    shell.push_dialog(dialog, cx);
}

/// Kontextmenü einer Kachel (Spec: Aufwachen, Verstecken, Registrierung
/// löschen) — als Dialog über den bestehenden ModalLayer (gleiche Elemente
/// wie `ContextMenuLayer` im QML: Connect/Wake/Hide/Delete).
pub(crate) fn open_host_menu(shell: &mut AppShell, entry: &ConsoleEntry, cx: &mut Context<AppShell>) {
    let weak = cx.entity().downgrade();

    let connect_entry_clone = entry.clone();
    let mut dialog = Dialog::new("host-menu", entry.name.clone(), t!("home.action.choose")).button(
        DialogButton::new(t!("home.action.connect"), ButtonVariant::Ghost).action(move |_window, cx| {
            let _ = weak.update(cx, |shell, cx| connect_entry(shell, &connect_entry_clone, cx));
        }),
    );

    if entry.registered.is_some() && !entry.addr.is_empty() {
        let weak = cx.entity().downgrade();
        let wake_entry_clone = entry.clone();
        dialog = dialog.button(
            DialogButton::new(t!("home.action.wake"), ButtonVariant::Ghost).action(move |_window, cx| {
                let _ = weak.update(cx, |shell, cx| wake_entry(shell, &wake_entry_clone, cx));
            }),
        );
    }

    // Verstecken (settings/hidden_hosts) — wie im C++ nur sinnvoll für
    // nicht registrierte Discovery-Hosts (registrierte würden sofort wieder
    // auftauchen).
    if let Some(mac) = entry.mac {
        if entry.registered.is_none() {
            let weak = cx.entity().downgrade();
            let name = entry.name.clone();
            dialog = dialog.button(
                DialogButton::new(t!("home.action.hide"), ButtonVariant::Ghost).action(move |_window, cx| {
                    let _ = weak.update(cx, |shell, cx| {
                        shell
                            .backend
                            .settings()
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .update(|s| s.add_hidden_host(chiaki_settings::hosts::HiddenHost::new(
                                HostMac::new(mac),
                                name.clone(),
                            )))
                            .ok();
                        shell.push_toast(
                            toast(ToastKind::Info, t!("home.action.hidden"), name.clone()),
                            cx,
                        );
                    });
                }),
            );
        }
    }

    if entry.registered.is_some() {
        let weak = cx.entity().downgrade();
        let delete_entry = entry.clone();
        dialog = dialog.button(
            DialogButton::new(t!("home.action.delete"), ButtonVariant::Danger).action(
                move |_window, cx| {
                    let _ = weak.update(cx, |shell, cx| {
                        open_delete_confirm(shell, &delete_entry, cx)
                    });
                },
            ),
        );
    }

    dialog = dialog.button(DialogButton::new(t!("common.cancel"), ButtonVariant::Ghost));
    shell.push_dialog(dialog, cx);
}

/// Bestätigungsdialog „Registrierung löschen“ (C++: shell.confirm(...) →
/// settings.deleteRegisteredHost).
fn open_delete_confirm(shell: &mut AppShell, entry: &ConsoleEntry, cx: &mut Context<AppShell>) {
    let weak = cx.entity().downgrade();
    let name = entry.name.clone();
    let mac = entry.mac;
    let dialog = Dialog::new(
        "delete-confirm",
        t!("home.action.delete_title"),
        t!("home.action.delete_confirm", name = name),
    )
    .button(DialogButton::new(t!("common.cancel"), ButtonVariant::Ghost))
    .button(
        DialogButton::new(t!("home.action.delete"), ButtonVariant::Danger).action(move |_window, cx| {
            let _ = weak.update(cx, |shell, cx| {
                if let Some(mac) = mac {
                    shell
                        .backend
                        .settings()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .update(|s| s.remove_registered_host(HostMac::new(mac)))
                        .ok();
                }
                shell.push_toast(
                    toast(ToastKind::Success, t!("home.action.deleted"), name.clone()),
                    cx,
                );
            });
        }),
    );
    shell.push_dialog(dialog, cx);
}

// ---------------------------------------------------------------------------
// Geteilte Kachel (ui-v3: Karte mit PS5-Render, 290×150)
// ---------------------------------------------------------------------------

/// Konsolen-Kachel: Klick = Verbinden, Rechtsklick = Kontextmenü.
/// Fokus-Handle kommt aus dem stabilen Puffer ([`regist_wizard::WizardState`]).
pub(crate) fn console_tile(
    i: usize,
    entry: &ConsoleEntry,
    focus: FocusHandle,
    shell: &mut AppShell,
    cx: &mut Context<AppShell>,
) -> gpui::AnyElement {
    let click_entry = entry.clone();
    let menu_entry = entry.clone();
    let direccion =
        crate::plus::direccion_visible(crate::plus::modo_streamer(&shell.backend), &entry.addr);

    // Fixe Kachelgröße außen (Inhalt füllt den Rahmen über size_full).
    div()
        .w(px(290.0))
        .h(px(150.0))
        .flex_none()
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |shell, _ev, _window, cx| open_host_menu(shell, &menu_entry, cx)),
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
                .on_click(cx.listener(move |shell, _ev, _window, cx| {
                    connect_entry(shell, &click_entry, cx)
                }))
                // Extra: dibujo de la consola (PS5/PS4) con los colores del tema; si no se sabe
                // el modelo, el ícono genérico de mando.
                .child(match entry.tipo() {
                    Some(tipo) => crate::consola::ilustracion_consola(tipo, 78.0, 112.0)
                        .into_any_element(),
                    None => div()
                        .w(px(78.0))
                        .h(px(112.0))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icons::icon(icons::paths::CONSOLE, 40.0, theme::text_secondary()))
                        .into_any_element(),
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .flex_1()
                        .min_w_0()
                        .child(
                            // Extra: estado y modelo («PS5», «PS4») con texto.
                            div()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .gap_1()
                                .child(StatusBadge::new(entry.status).label(entry.status_label))
                                .children(entry.tipo().map(crate::consola::insignia_consola)),
                        )
                        .child(
                            div()
                                // gpui-0.2.2-Quirk: `text_ellipsis` ellipsiert in
                                // verschachtelten Flex-Spalten bereits bei kurzen
                                // Texten — deshalb hier nur Clip + Einzeilig.
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_size(px(theme::SIZE_HEADLINE))
                                .font_weight(FontWeight(theme::WEIGHT_HEADLINE))
                                .text_color(theme::text_primary())
                                .child(entry.name.clone()),
                        )
                        .child(
                            div()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_size(px(theme::SIZE_CAPTION))
                                .text_color(theme::text_secondary())
                                .child(direccion),
                        )
                        .children(entry.running_app.clone().map(|app| {
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .min_w_0()
                                .child(icons::icon(icons::paths::PULSE, 12.0, theme::success()))
                                .child(
                                    div()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_size(px(theme::SIZE_CAPTION))
                                        .text_color(theme::text_primary())
                                        .child(app),
                                )
                        })),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_aus_host_id_wie_cpp_fromhex() {
        // 12 Hex-Zeichen → 6 Bytes (Discovery-Standardfall).
        assert_eq!(
            mac_from_host_id("AABBCCDDEEFF"),
            Some([0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff])
        );
        // falsche Länge → None (GetHostMAC: zero-MAC-Abweisung).
        assert_eq!(mac_from_host_id("AABBCC"), None);
        assert_eq!(mac_from_host_id("C0FFEE1122334455"), None);
        // Nicht-Hex-Zeichen werden übersprungen (QByteArray::fromHex).
        assert_eq!(
            mac_from_host_id("aa:bb:cc:dd:ee:ff"),
            Some([0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff])
        );
    }
}
