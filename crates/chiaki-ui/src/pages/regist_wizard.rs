//! Registrierungs-Zustand und -Protokoll (die Anzeige ist seit dem Rediseño
//! `pages::agregar`, «Agregar consola»).
//!
//! Der Flow ist 1:1 an `qml2/components/RegistWizard.qml` +
//! `QmlBackend::registerHost` (qmlbackend.cpp) portiert:
//! * Target-Presets: PS4 < 7.0 (800) / 7.0–8.0 (900) / ≥ 8.0 (1000) / PS5
//!   (1000100) — PS4 < 7.0 nutzt die PSN-Online-ID, alle anderen die
//!   8-Byte-PSN-Account-ID (Base64).
//! * Account-ID wird aus `settings.psn_account_id` (Base64 der 8 Bytes)
//!   vorausgefüllt (C++: `accountIdField.value = Chiaki.settings.psnAccountId`).
//! * PIN: exakt 8 Ziffern; Konsolen-PIN: leer oder 4 Ziffern.
//! * „Registrieren“ startet `backend.sessions().regist_host()` (chiaki_core::
//!   regist); Erfolg/Fehler kommen über das RegistHandle + `UiEvent::Regist`
//!   (Notify in app.rs).
//!
//! [`WizardState`] ist zugleich der Seitenzustand-Container (CONTRACT-UI §5:
//! „Neue Shell-Felder für Seitenzustand sind erlaubt“) — siehe Report.

use gpui::{Context, FocusHandle};

use crate::app::AppShell;
use crate::backend::RegistRequest;
use chiaki_i18n::t;

/// Dirección para buscar la consola en toda la red local.
pub const BROADCAST: &str = "255.255.255.255";

/// Target-Presets des Wizards (Werte = ChiakiTarget, wie im C++-QML).
pub(crate) fn target_presets() -> [(chiaki_settings::hosts::Target, &'static str, &'static str); 4] {
    [
        (
            chiaki_settings::hosts::Target::Ps4Eight,
            t!("regist.ps4_pre7"),
            t!("regist.with_online_id"),
        ),
        (
            chiaki_settings::hosts::Target::Ps4Nine,
            t!("regist.ps4_7_8"),
            t!("regist.with_account_id"),
        ),
        (
            chiaki_settings::hosts::Target::Ps4Ten,
            t!("regist.ps4_8"),
            t!("regist.with_account_id"),
        ),
        (
            chiaki_settings::hosts::Target::Ps5One,
            t!("regist.ps5"),
            t!("regist.with_account_id"),
        ),
    ]
}

/// Seitenzustand: Wizard + Konsolen-Seite (Filter, Manueller-Host-Formular)
/// + wiederverwendbare Kachel-Fokus-Handles. Liegt als EIN neues pub-Feld
/// auf der AppShell (CONTRACT-UI §5), damit die Seiten keine globalen
/// Stati brauchen; Fokus-Handles werden nie pro Frame neu erzeugt.
pub struct WizardState {
    /// Paso actual del asistente (índice en `pages::agregar::pasos`).
    pub step: usize,
    /// Gewählter Konsolen-Typ.
    pub target: chiaki_settings::hosts::Target,
    /// Ziel-Host (IP oder 255.255.255.255 für Broadcast).
    pub host: String,
    /// PSN-Account-ID Base64 (PS4 ≥ 7.0 / PS5).
    pub account_id: String,
    /// Extra: PSN-Online-ID (solo PS4 < 7.0).
    pub online_id: String,
    /// Remote-Play-PIN (8 Ziffern).
    pub pin: String,
    /// Optionaler Konsolen-Login-PIN (4 Ziffern).
    pub console_pin: String,
    /// Laufender/beendeter Regist-Flow.
    pub regist: Option<crate::backend::RegistHandle>,

    // Extra (rediseño): lo que eligió en el asistente nuevo (`pages::agregar`).
    /// Qué se agrega (`None` = todavía en «Qué conectas»).
    pub clase: Option<crate::pages::agregar::Clase>,
    /// Lo elegido en «Tu consola» / «Dispositivo»: la dirección de la PS, el id de la Xbox o
    /// el nombre de la capturadora.
    pub elegida: Option<String>,
    /// Extra: la consola que va a la capturadora HDMI (en «Tu consola»).
    pub fuente_captura: chiaki_settings::captura::Fuente,
    /// La dirección de la consola se escribe a mano.
    pub ip_a_mano: bool,
    /// El ID de cuenta se escribe a mano (avanzado).
    pub id_a_mano: bool,
    /// Se ve el PIN de inicio de sesión de la consola.
    pub mas_opciones: bool,
    /// Se ven los detalles técnicos de un error.
    pub detalles: bool,
    /// Al dibujar, el foco va a lo primero del paso (se acaba de cambiar).
    pub enfocar: bool,
    /// Focos de las tarjetas, filas y botones del asistente.
    pub focos: crate::components::Focos,
    pub codigo_focus: FocusHandle,
    pub online_focus: FocusHandle,

    // Fokus-Handles der Eingabefelder (nie pro Frame neu erzeugen).
    pub host_focus: FocusHandle,
    pub account_focus: FocusHandle,
    pub pin_focus: FocusHandle,
    pub console_pin_focus: FocusHandle,

    /// Konsolen-Filter der Konsolen-Seite (Alle/Bereit/Offline/PSN).
    pub console_filter: crate::pages::consoles::ConsoleFilter,
    /// Manueller-Host-Formular (Konsolen-Seite).
    pub manual_host: String,
    pub manual_host_focus: FocusHandle,
    /// Von der Home-Seite angefordert: Manueller-Host-Feld fokussieren.
    pub manual_focus_pending: bool,
    /// Kachel-Fokus-Handles (Home + Konsolen; stabil über Frames/Seiten).
    pub tile_focus: Vec<FocusHandle>,
    /// Weitere Fokus-Handles für Seiten-Buttons (Hero-„Verbinden“, Filter-
    /// Chips, Seiten-Aktionen) — ebenfalls nie pro Frame neu erzeugt.
    pub ui_focus: Vec<FocusHandle>,
}

impl WizardState {
    pub(crate) fn new(cx: &mut Context<AppShell>) -> Self {
        Self {
            step: 0,
            target: chiaki_settings::hosts::Target::Ps5One,
            host: BROADCAST.into(),
            account_id: String::new(),
            online_id: String::new(),
            pin: String::new(),
            console_pin: String::new(),
            regist: None,
            clase: None,
            elegida: None,
            fuente_captura: chiaki_settings::captura::Fuente::Desconocida,
            ip_a_mano: false,
            id_a_mano: false,
            mas_opciones: false,
            detalles: false,
            enfocar: false,
            focos: crate::components::Focos::default(),
            codigo_focus: crate::components::foco(cx),
            online_focus: crate::components::foco(cx),
            host_focus: crate::components::foco(cx),
            account_focus: crate::components::foco(cx),
            pin_focus: crate::components::foco(cx),
            console_pin_focus: crate::components::foco(cx),
            console_filter: crate::pages::consoles::ConsoleFilter::All,
            manual_host: String::new(),
            manual_host_focus: crate::components::foco(cx),
            manual_focus_pending: false,
            tile_focus: Vec::new(),
            ui_focus: Vec::new(),
        }
    }

    /// Wizard zurücksetzen (Beim Öffnen): PSN-Account-ID aus den Settings
    /// vorausfüllen (C++: `accountIdField.value = Chiaki.settings.psnAccountId`).
    pub(crate) fn reset(&mut self, account_id_b64: &str) {
        self.step = 0;
        self.target = chiaki_settings::hosts::Target::Ps5One;
        self.host = BROADCAST.into();
        self.account_id = account_id_b64.to_string();
        self.online_id.clear();
        self.pin.clear();
        self.console_pin.clear();
        self.regist = None;
        self.clase = None;
        self.elegida = None;
        self.ip_a_mano = false;
        self.id_a_mano = false;
        self.mas_opciones = false;
        self.detalles = false;
        self.enfocar = true;
    }

    /// Kachel-Fokus-Handles auf n Konsolen synchronisieren (bestehende
    /// Handles bleiben erhalten — Fokus-Springen beim Re-Render vermeiden).
    pub(crate) fn sync_tile_focus(
        &mut self,
        n: usize,
        cx: &mut Context<AppShell>,
    ) -> Vec<FocusHandle> {
        self.tile_focus.resize_with(n, || crate::components::foco(cx));
        self.tile_focus.clone()
    }

    /// Fokus-Handle-Pool für Seiten-Buttons (Hero-„Verbinden“, Filter-Chips,
    /// Seiten-Aktionen) synchronisieren.
    pub(crate) fn sync_ui_focus(
        &mut self,
        n: usize,
        cx: &mut Context<AppShell>,
    ) -> Vec<FocusHandle> {
        self.ui_focus.resize_with(n, || crate::components::foco(cx));
        self.ui_focus.clone()
    }
}

/// Wizard öffnen (von Home/Konsolen/Info): Zustand zurücksetzen, Account-ID
/// vorausfüllen, Overlay aktivieren.
pub fn open(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    let account = shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .psn_account_id();
    shell.regist_wizard.reset(&account);
    shell.show_regist_wizard = true;
    cx.notify();
}

/// Sind die Eingaben gültig (Registrieren freischalten)?
pub(crate) fn auth_valid(shell: &AppShell) -> bool {
    let state = &shell.regist_wizard;
    datos_validos(state.target, &state.account_id, &state.online_id, &state.pin, &state.console_pin)
}

/// Extra: la validación sin la shell (para probarla).
pub(crate) fn datos_validos(
    target: chiaki_settings::hosts::Target,
    account_id: &str,
    online_id: &str,
    pin: &str,
    console_pin: &str,
) -> bool {
    let pin_ok = pin.len() == 8 && pin.chars().all(|c| c.is_ascii_digit());
    let cpin_ok = console_pin.is_empty()
        || (console_pin.len() == 4 && console_pin.chars().all(|c| c.is_ascii_digit()));
    let account_ok = if target == chiaki_settings::hosts::Target::Ps4Eight {
        !online_id.trim().is_empty()
    } else {
        chiaki_settings::psn::account_id_to_bytes(account_id.trim()).is_some()
    };
    pin_ok && cpin_ok && account_ok
}

/// „Registrieren“: RegistRequest bauen (1:1 wie QmlBackend::registerHost —
/// Online-ID nur bei PS4 < 7.0, sonst Account-ID; Broadcast bei
/// 255.255.255.255) und den Flow im Backend starten. Extra: devuelve si empezó.
pub(crate) fn start_regist(shell: &mut AppShell, cx: &mut Context<AppShell>) -> bool {
    let state = &shell.regist_wizard;
    let host = state.host.trim().to_string();
    if host.is_empty() {
        return false;
    }
    let pin: u32 = state.pin.trim().parse().unwrap_or(0);
    let console_pin: u32 = state.console_pin.trim().parse().unwrap_or(0);
    let ps4_pre7 = state.target == chiaki_settings::hosts::Target::Ps4Eight;
    let (psn_online_id, psn_account_id) = if ps4_pre7 {
        (Some(state.online_id.trim().to_string()), None)
    } else {
        (None, chiaki_settings::psn::account_id_to_bytes(state.account_id.trim()))
    };
    let request = RegistRequest {
        host: host.clone(),
        target: state.target,
        broadcast: host == BROADCAST,
        psn_online_id,
        psn_account_id,
        pin,
        console_pin,
    };
    tracing::info!("Registration wizard: starting regist");
    shell.regist_wizard.regist = Some(shell.backend.sessions().regist_host(request));
    cx.notify();
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use chiaki_settings::hosts::Target;

    #[test]
    fn el_codigo_tiene_ocho_digitos_y_el_pin_de_consola_cuatro_o_ninguno() {
        let cuenta = "eVr/5uFEAHE=";
        assert!(datos_validos(Target::Ps5One, cuenta, "", "12345678", ""));
        assert!(datos_validos(Target::Ps5One, cuenta, "", "12345678", "0000"));
        assert!(!datos_validos(Target::Ps5One, cuenta, "", "1234567", ""));
        assert!(!datos_validos(Target::Ps5One, cuenta, "", "12345678", "123"));
        assert!(!datos_validos(Target::Ps5One, "no-es-base64", "", "12345678", ""));
    }

    #[test]
    fn una_ps4_vieja_pide_el_id_en_linea() {
        assert!(!datos_validos(Target::Ps4Eight, "eVr/5uFEAHE=", "", "12345678", ""));
        assert!(datos_validos(Target::Ps4Eight, "", "alguien", "12345678", ""));
    }
}
