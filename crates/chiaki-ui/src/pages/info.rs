//! Info / Erste Schritte (ui-v2-spec §2.5): 3 Onboarding-Karten —
//! Willkommen & Portable-Modus (mit Daten-Pfad), PSN verbinden, Konsole
//! registrieren — plus About-Zeile (Version, Log-Verzeichnis).
//!
//! Referenz: `qml2/pages/InfoPage.qml` + `qml2/pages`-Onboarding-Entscheid
//! (Spec §2.5: „3 Karten … Überspringbar“).

use gpui::{div, px, Context, FontWeight, IntoElement, ParentElement as _, Styled, Window};

use crate::app::AppShell;
use crate::components::{Button, ButtonVariant, Card, SectionLabel};
use crate::icons;
use crate::pages::regist_wizard;
use crate::pages::{page_header, page_scaffold};
use crate::theme;
use chiaki_i18n::t;

pub fn page(
    shell: &mut AppShell,
    window: &mut Window,
    cx: &mut Context<AppShell>,
) -> impl IntoElement {
    let mut children: Vec<gpui::AnyElement> = Vec::new();
    children.push(page_header(
        shell,
        t!("info.title"),
        Some(t!("info.subtitle")),
        window,
        cx,
    ));

    // Extra: what's new in this version (and the earlier ones), first.
    children.push(crate::novedades::tarjeta(cx));

    let portable = chiaki_settings::app_paths::is_portable();
    let base = chiaki_settings::app_paths::base_path().display().to_string();

    // Die 3 Karten des First-Run-Onboardings (Spec §2.5).
    children.push(
        div()
            .grid()
            .grid_cols(3)
            .gap(px(theme::SP_4))
            .child(
                Card::new("card-welcome")
                    .child(icons::icon(icons::paths::INFO, 24.0, theme::accent()))
                    .child(
                        div()
                            .text_size(px(theme::SIZE_HEADLINE))
                            .font_weight(FontWeight(theme::WEIGHT_HEADLINE))
                            .text_color(theme::text_primary())
                            .child(t!("info.welcome_title")),
                    )
                    .child(
                        div()
                            .text_size(px(theme::SIZE_BODY))
                            .text_color(theme::text_secondary())
                            .child(t!("info.welcome_desc")),
                    )
                    .child(info_line(
                        t!("info.mode"),
                        if portable { t!("info.portable") } else { t!("info.user_dir") },
                    ))
                    .child(info_line(t!("info.data_folder"), &base)),
            )
            .child(
                Card::new("card-psn")
                    .child(icons::icon(icons::paths::GLOBE, 24.0, theme::accent()))
                    .child(
                        div()
                            .text_size(px(theme::SIZE_HEADLINE))
                            .font_weight(FontWeight(theme::WEIGHT_HEADLINE))
                            .text_color(theme::text_primary())
                            .child(t!("info.psn_title")),
                    )
                    .child(
                        div()
                            .text_size(px(theme::SIZE_BODY))
                            .text_color(theme::text_secondary())
                            .child(t!("info.psn_desc")),
                    )
                    .child(
                        // wry/WebView2-PSN-Login (psn_login.rs): Tokens +
                        // Account-ID in den Settings speichern; Erfolg/Misserfolg
                        // kommt als Toast-UiEvent zurück.
                        Button::new("info-psn", t!("info.psn_button"))
                            .on_click(cx.listener(|shell, _ev, _window, _cx| {
                                crate::psn_login::start_psn_login_for_settings(
                                    shell.backend.settings().clone(),
                                    shell.backend.event_sender(),
                                );
                            })),
                    ),
            )
            .child(
                Card::new("card-regist")
                    .child(icons::icon(icons::paths::CONSOLE, 24.0, theme::accent()))
                    .child(
                        div()
                            .text_size(px(theme::SIZE_HEADLINE))
                            .font_weight(FontWeight(theme::WEIGHT_HEADLINE))
                            .text_color(theme::text_primary())
                            .child(t!("consoles.register")),
                    )
                    .child(
                        div()
                            .text_size(px(theme::SIZE_BODY))
                            .text_color(theme::text_secondary())
                            .child(t!("info.regist_desc")),
                    )
                    .child(
                        Button::new("info-regist", t!("info.get_started"))
                            .variant(ButtonVariant::Primary)
                            .on_click(cx.listener(|shell, _ev, _window, cx| {
                                regist_wizard::open(shell, cx);
                            })),
                    ),
            )
            .into_any_element(),
    );

    // About-Zeile (Version + Log-Verzeichnis).
    children.push(
        Card::new("card-about")
            .child(SectionLabel::new(t!("info.about")))
            .child(info_line(
                t!("info.version"),
                &format!("Axolot {}", env!("CARGO_PKG_VERSION")),
            ))
            .child(info_line(t!("info.log_dir"), &chiaki_settings::app_paths::log_dir().display().to_string()))
            .child(
                div()
                    .text_size(px(theme::SIZE_CAPTION))
                    .text_color(theme::text_secondary())
                    // Extra (Linux): la versión de Linux no dice «solo Windows».
                    .child(if cfg!(windows) { t!("info.credits") } else { t!("info.credits_linux") }),
            )
            .child(
                div()
                    .text_size(px(theme::SIZE_CAPTION))
                    .text_color(theme::text_secondary())
                    // Extra: que nadie lo revenda (ver aviso_gratis).
                    .child(aviso_gratis()),
            )
            .into_any_element(),
    );

    page_scaffold(children)
}

/// Extra: «es gratis; descárgalo solo de la página oficial», con la página de las versiones.
pub(crate) fn aviso_gratis() -> String {
    aviso_gratis_en(chiaki_i18n::actual())
}

/// [`aviso_gratis`] en un idioma dado, sin cambiar el idioma en uso.
fn aviso_gratis_en(idioma: &'static chiaki_i18n::Idioma) -> String {
    let url = format!("https://github.com/{}/releases", chiaki_plus::actualizar::REPO);
    idioma.t("info.free_notice").replace("{url}", &url)
}

/// Kleine Label/Wert-Zeile (wie InfoRow im QML).
fn info_line(label: &str, value: &str) -> gpui::AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(theme::SP_1))
        .child(
            div()
                .text_size(px(theme::SIZE_CAPTION))
                .font_weight(FontWeight(theme::WEIGHT_CAPTION))
                .text_color(theme::text_secondary())
                .child(label.to_uppercase()),
        )
        .child(
            div()
                .text_size(px(theme::SIZE_CAPTION))
                .text_color(theme::text_primary())
                .child(value.to_string()),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    /// El aviso de «es gratis» lleva la página de las versiones en todos los idiomas. Sin cambiar
    /// el idioma en uso: las otras pruebas corren a la vez y comparan textos.
    #[test]
    fn el_aviso_gratis_lleva_la_pagina_oficial() {
        for idioma in chiaki_i18n::idiomas() {
            let aviso = super::aviso_gratis_en(idioma);
            assert_ne!(aviso, "info.free_notice", "{}: falta el texto", idioma.id);
            assert!(!aviso.contains("{url}"), "{}: {aviso}", idioma.id);
            assert!(aviso.contains("https://github.com/"), "{}: {aviso}", idioma.id);
        }
    }
}
