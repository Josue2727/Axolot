//! Extra: what's new in each version.
//!
//! The notes are in the locale files (`novedades.toml`), one key per version (`v1_0_2`): the
//! first lines are a summary and each `- ` line is one change, `**Title**: text`. About shows
//! this version's notes (and the earlier ones), and the first time a newer version opens, a
//! dialog lists what changed since the version whose notes were last shown.

use std::cmp::Ordering;

use chiaki_i18n::t;
use chiaki_plus::actualizar::comparar;
use gpui::{
    div, prelude::FluentBuilder as _, px, AnyElement, Context, FontWeight, IntoElement,
    ParentElement as _, Styled,
};

use crate::app::{AppShell, Route};
use crate::components::{Button, ButtonVariant, Card, Dialog, DialogButton, SectionLabel};
use crate::theme;

/// The versions with release notes, newest first. A new version adds itself here and its
/// `v<major>_<minor>_<patch>` text to every `novedades.toml` (the tests check that the version
/// being built is here, in every language).
pub const VERSIONES: &[&str] = &["1.0.3", "1.0.2", "1.0.0"];

/// The docs site, where the full release notes are.
const DOCS: &str = "https://docs.mjosue.me";

/// The notes of one version.
#[derive(Debug, Clone, PartialEq)]
pub struct Notas {
    pub version: &'static str,
    pub resumen: String,
    pub cambios: Vec<Cambio>,
}

/// One change: a short title (bold) and what it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Cambio {
    pub titulo: Option<String>,
    pub texto: String,
}

/// The version being run.
pub fn actual() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn clave(version: &str) -> String {
    format!("novedades.v{}", version.replace('.', "_"))
}

/// Direction marks the translations put at the start of right-to-left lines.
const MARCAS: [char; 2] = ['\u{200F}', '\u{200E}'];

/// Reads the text of one version (see the module docs).
pub fn interpretar(version: &'static str, texto: &str) -> Notas {
    let mut resumen: Vec<&str> = Vec::new();
    let mut cambios: Vec<Cambio> = Vec::new();
    for linea in texto.lines() {
        let l = linea.trim().trim_start_matches(MARCAS).trim();
        if l.is_empty() {
            continue;
        }
        if let Some(c) = l.strip_prefix("- ") {
            cambios.push(cambio(c.trim()));
        } else if let Some(ultimo) = cambios.last_mut() {
            // A change that goes on in the next line.
            ultimo.texto.push(' ');
            ultimo.texto.push_str(l);
        } else {
            resumen.push(l);
        }
    }
    Notas {
        version,
        resumen: resumen.join(" "),
        cambios,
    }
}

fn cambio(c: &str) -> Cambio {
    if let Some(resto) = c.strip_prefix("**") {
        if let Some(fin) = resto.find("**") {
            let titulo = resto[..fin].trim().trim_end_matches([':', '：']).trim();
            let texto = resto[fin + 2..]
                .trim_start()
                .trim_start_matches([':', '：'])
                .trim();
            return Cambio {
                titulo: Some(titulo.to_owned()),
                texto: texto.to_owned(),
            };
        }
    }
    Cambio {
        titulo: None,
        texto: c.to_owned(),
    }
}

/// The notes of `version` in the current language (or in English).
pub fn de(version: &'static str) -> Option<Notas> {
    let texto = chiaki_i18n::t_opcional(&clave(version))?;
    let mut n = interpretar(version, texto);
    if chiaki_i18n::actual().rtl() {
        // The marks were taken off to read the lines: they go back on what is shown.
        let rtl = |s: &mut String| s.insert(0, '\u{200F}');
        rtl(&mut n.resumen);
        for c in &mut n.cambios {
            if let Some(t) = &mut c.titulo {
                rtl(t);
            }
            rtl(&mut c.texto);
        }
    }
    Some(n)
}

/// The versions after `vista` up to `hasta`, newest first. With `vista` empty (nothing shown
/// yet), only `hasta`.
fn versiones_desde(vista: &str, hasta: &str) -> Vec<&'static str> {
    VERSIONES
        .iter()
        .copied()
        .filter(|v| comparar(v, hasta) != Some(Ordering::Greater))
        .filter(|v| {
            if vista.is_empty() {
                *v == hasta
            } else {
                comparar(v, vista) == Some(Ordering::Greater)
            }
        })
        .collect()
}

/// The notes of the versions before this one, newest first.
fn anteriores() -> Vec<Notas> {
    VERSIONES
        .iter()
        .copied()
        .filter(|v| comparar(v, actual()) == Some(Ordering::Less))
        .filter_map(de)
        .collect()
}

/// The docs page with the release notes (at `version`'s section), in the current language.
pub fn enlace(version: Option<&str>) -> String {
    enlace_en(chiaki_i18n::actual().id, version)
}

fn enlace_en(idioma: &str, version: Option<&str>) -> String {
    // The docs use the same languages; English is at the root and Latin American Spanish is `es`.
    let carpeta = match idioma {
        "en" => String::new(),
        "es-419" => "es/".to_owned(),
        otro => format!("{}/", otro.to_lowercase()),
    };
    let base = format!("{DOCS}/{carpeta}about/releases/");
    match version {
        // Starlight's heading ids drop the dots: «## 1.0.2» is `#102`.
        Some(v) => format!("{base}#{}", v.replace('.', "")),
        None => base,
    }
}

/// At startup: if this version's notes haven't been shown, show them (once).
pub(crate) fn al_abrir(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    // Not in tests or in the design captures (made-up data).
    if cfg!(test) || crate::captura_ui::pedido().is_some() {
        return;
    }
    let vista = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        s.plus_novedades_vistas()
    };
    if !vista.is_empty() && comparar(&vista, actual()) != Some(Ordering::Less) {
        return;
    }
    // A new install (the welcome is still to come): nothing changed for this person.
    if shell.bienvenida.is_some() {
        guardar(shell, actual());
        return;
    }
    // Opened straight into a stream, «Who's playing?» or TV mode: the next time.
    if matches!(shell.route, Route::Stream(_)) || shell.quien_juega.is_some() || shell.tv_al_abrir {
        return;
    }
    mostrar(shell, &vista, cx);
}

fn guardar(shell: &AppShell, version: &str) {
    let mut s = shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    s.set_plus_novedades_vistas(version.to_owned());
    if let Err(e) = s.save() {
        tracing::warn!("release notes: could not save the version shown: {e}");
    }
}

/// The dialog with what changed after `vista` (all of this version's notes if it's empty).
pub(crate) fn mostrar(shell: &mut AppShell, vista: &str, cx: &mut Context<AppShell>) {
    let notas: Vec<Notas> = versiones_desde(vista, actual())
        .into_iter()
        .filter_map(de)
        .collect();
    if crate::captura_ui::pedido().is_none() {
        guardar(shell, actual());
    }
    let Some(primera) = notas.first() else {
        return;
    };
    let varias = notas.len() > 1;
    let separador = t!("novedades.separador");
    let items: Vec<String> = notas
        .iter()
        .flat_map(|n| {
            n.cambios.iter().map(move |c| {
                let t = match &c.titulo {
                    Some(titulo) => format!("{titulo}{separador}{}", c.texto),
                    None => c.texto.clone(),
                };
                if varias {
                    format!("{} · {t}", n.version)
                } else {
                    t
                }
            })
        })
        .collect();
    let url = enlace(Some(primera.version));
    let dialogo = Dialog::new(
        "novedades",
        t!("novedades.actualizada", version = actual()),
        primera.resumen.clone(),
    )
    .items(items)
    .button(
        DialogButton::new(t!("novedades.todas"), ButtonVariant::Ghost)
            .action(move |_, cx| cx.open_url(&url)),
    )
    .button(DialogButton::new(t!("common.ok"), ButtonVariant::Primary));
    shell.push_dialog(dialogo, cx);
}

/// About's card: this version's notes, the earlier versions' summaries and the full notes.
pub(crate) fn tarjeta(cx: &mut Context<AppShell>) -> AnyElement {
    let notas = de(actual());
    let anteriores = anteriores();
    let mut card = Card::new("card-novedades").child(SectionLabel::new(t!(
        "novedades.titulo",
        version = actual()
    )));
    if let Some(n) = notas {
        card = card
            .when(!n.resumen.is_empty(), |c| {
                c.child(
                    div()
                        .text_size(px(theme::SIZE_BODY))
                        .text_color(theme::text_primary())
                        .child(n.resumen.clone()),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme::SP_2))
                    .children(n.cambios.iter().map(fila)),
            );
    }
    if !anteriores.is_empty() {
        card = card
            .child(
                div()
                    .pt(px(theme::SP_2))
                    .child(SectionLabel::new(t!("novedades.anteriores"))),
            )
            .children(anteriores.into_iter().map(|n| {
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .font_weight(FontWeight(600.0))
                            .text_color(theme::text_primary())
                            .child(n.version),
                    )
                    .child(
                        div()
                            .text_size(px(theme::SIZE_CAPTION))
                            .text_color(theme::text_secondary())
                            .child(n.resumen),
                    )
            }));
    }
    card.child(
        div().pt(px(theme::SP_2)).child(
            Button::new("novedades-todas", t!("novedades.todas"))
                .variant(ButtonVariant::Ghost)
                .on_click(cx.listener(|_, _, _, cx| cx.open_url(&enlace(None)))),
        ),
    )
    .into_any_element()
}

fn fila(c: &Cambio) -> impl IntoElement {
    div()
        .flex()
        .gap(px(theme::SP_2))
        .child(div().text_color(theme::accent_soft()).child("•"))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .when_some(c.titulo.clone(), |d, titulo| {
                    d.child(
                        div()
                            .font_weight(FontWeight(600.0))
                            .text_color(theme::text_primary())
                            .child(titulo),
                    )
                })
                .child(
                    div()
                        .text_size(px(theme::SIZE_CAPTION))
                        .text_color(theme::text_secondary())
                        .child(c.texto.clone()),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_el_resumen_y_los_cambios() {
        let n = interpretar(
            "9.9.9",
            "A summary\nthat goes on.\n\n- **First**: one thing\n  and more.\n- **Deuxième** : autre\n- **三つ目**：もの\n- No title here\n",
        );
        assert_eq!(n.resumen, "A summary that goes on.");
        assert_eq!(
            n.cambios,
            vec![
                Cambio {
                    titulo: Some("First".into()),
                    texto: "one thing and more.".into()
                },
                Cambio {
                    titulo: Some("Deuxième".into()),
                    texto: "autre".into()
                },
                Cambio {
                    titulo: Some("三つ目".into()),
                    texto: "もの".into()
                },
                Cambio {
                    titulo: None,
                    texto: "No title here".into()
                },
            ]
        );
        // Right-to-left lines come with a mark first; a title can end in its own colon.
        let n = interpretar("9.9.9", "\u{200F}ملخص\n\u{200F}- **عنوان:** نص");
        assert_eq!(n.resumen, "ملخص");
        assert_eq!(n.cambios[0].titulo.as_deref(), Some("عنوان"));
        assert_eq!(n.cambios[0].texto, "نص");
    }

    #[test]
    fn versiones_nuevas_desde_la_vista() {
        assert_eq!(versiones_desde("", "1.0.2"), vec!["1.0.2"]);
        assert_eq!(versiones_desde("1.0.0", "1.0.2"), vec!["1.0.2"]);
        assert!(versiones_desde("1.0.2", "1.0.2").is_empty());
        assert_eq!(versiones_desde("0.9.0", "1.0.2"), vec!["1.0.2", "1.0.0"]);
        // Never the notes of a version newer than the one running.
        assert_eq!(versiones_desde("1.0.0", "1.0.0"), Vec::<&str>::new());
    }

    #[test]
    fn de_la_mas_nueva_a_la_mas_vieja() {
        for par in VERSIONES.windows(2) {
            assert_eq!(comparar(par[0], par[1]), Some(Ordering::Greater), "{par:?}");
        }
    }

    /// The version being built has notes, with at least one change, in every language; every
    /// listed version has its text everywhere.
    #[test]
    fn la_version_actual_tiene_notas_en_todos_los_idiomas() {
        assert!(
            VERSIONES.contains(&actual()),
            "add {} to VERSIONES and its notes to novedades.toml",
            actual()
        );
        for idioma in chiaki_i18n::idiomas() {
            for v in VERSIONES {
                let k: &'static str = Box::leak(clave(v).into_boxed_str());
                assert!(idioma.tiene(k), "{}: no {k}", idioma.id);
                let n = interpretar(v, idioma.t(k));
                assert!(
                    !n.resumen.is_empty(),
                    "{}: {k} without a summary",
                    idioma.id
                );
                if *v == actual() {
                    assert!(!n.cambios.is_empty(), "{}: {k} without changes", idioma.id);
                    assert!(
                        n.cambios
                            .iter()
                            .all(|c| c.titulo.is_some() && !c.texto.is_empty()),
                        "{}: {k} has a change without a title or a text",
                        idioma.id
                    );
                }
            }
        }
    }

    #[test]
    fn enlace_a_las_docs_en_cada_idioma() {
        assert_eq!(
            enlace_en("en", None),
            "https://docs.mjosue.me/about/releases/"
        );
        assert_eq!(
            enlace_en("es-419", Some("1.0.2")),
            "https://docs.mjosue.me/es/about/releases/#102"
        );
        assert_eq!(
            enlace_en("pt-BR", Some("1.0.0")),
            "https://docs.mjosue.me/pt-br/about/releases/#100"
        );
        assert_eq!(
            enlace_en("zh-TW", None),
            "https://docs.mjosue.me/zh-tw/about/releases/"
        );
        assert_eq!(
            enlace_en("fil", None),
            "https://docs.mjosue.me/fil/about/releases/"
        );
    }
}
