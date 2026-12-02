//! Presets in Settings: the picture preset select (Image section) and Settings › Stream ›
//! "Your presets" (save the current settings with a name; use, export, import and delete them).
//! The files and their checks live in `chiaki_settings::presets`.

use std::path::PathBuf;

use chiaki_i18n::t;
use chiaki_settings::presets::{self, Imagen, Propio};
use gpui::{
    div, px, AnyElement, AsyncApp, Context, FontWeight, IntoElement, ParentElement as _,
    PathPromptOptions, Styled, WeakEntity,
};

use crate::app::AppShell;
use crate::components::{Button, ButtonVariant, SelectOption, TextField, ToastData, ToastKind};
use crate::theme;

use super::{
    commit_setting, custom_row, mutate_state, select_row, update_shell, SRow, Section,
    SettingsUiState,
};

/// Name of a built-in picture preset.
pub(crate) fn nombre_imagen(p: Imagen) -> &'static str {
    match p {
        Imagen::Natural => t!("presets.imagen_natural"),
        Imagen::Vivo => t!("presets.imagen_vivo"),
        Imagen::Cine => t!("presets.imagen_cine"),
        Imagen::PixelPerfecto => t!("presets.imagen_pixel"),
        Imagen::RetroCrt => t!("presets.imagen_retro"),
    }
}

/// The picture preset select, first row of the Image section.
pub(crate) fn fila_imagen(actual: Option<Imagen>) -> SRow {
    // Retro CRT is the capture card viewer's CRT filter, which only the Windows viewer has.
    let mut opciones: Vec<SelectOption> = Imagen::TODOS
        .into_iter()
        .filter(|p| cfg!(windows) || *p != Imagen::RetroCrt || actual == Some(*p))
        .map(|p| SelectOption::new(p.id(), nombre_imagen(p)))
        .collect();
    if actual.is_none() {
        opciones.push(SelectOption::new("custom", t!("presets.imagen_a_mano")));
    }
    select_row(
        "plus-imagen-preset",
        t!("presets.imagen"),
        Some(t!("presets.imagen_desc")),
        "preset imagen picture look estilo style natural vivo vivid cine cinema pixel perfecto perfect retro crt",
        true,
        opciones,
        actual.map_or("custom", Imagen::id),
        |v, s| {
            if let Some(p) = Imagen::de_id(v) {
                presets::aplicar_imagen(s, p);
                crate::plus::aplicar_nitidez(s);
                tracing::info!("settings: picture preset {}", p.id());
            }
        },
    )
}

/// The saved presets, read from disk only when the list is empty (first visit or after a
/// change), never on every frame.
fn lista(shell: &AppShell, cx: &mut Context<AppShell>) -> (PathBuf, Vec<(PathBuf, Propio)>) {
    let carpeta = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        presets::carpeta(&s)
    };
    let state = cx.global_mut::<SettingsUiState>();
    let lista = state
        .presets
        .get_or_insert_with(|| presets::listar(&carpeta))
        .clone();
    (carpeta, lista)
}

/// «1080p · 60 fps · HEVC» from the preset's home PS5 values, or how many settings it has.
fn resumen(p: &Propio) -> String {
    let v = |k: &str| p.valores.get(k).map(ToString::to_string);
    match (
        v("stream.home.ps5.resolution"),
        v("stream.home.ps5.fps"),
        v("stream.home.ps5.codec"),
    ) {
        (Some(res), Some(fps), Some(codec)) => {
            let codec = match codec.as_str() {
                "h264" => "H.264",
                "hevc_hdr" => "HEVC HDR",
                _ => "HEVC",
            };
            format!("{res} · {fps} fps · {codec}")
        }
        _ => t!("presets.ajustes_n", n = p.valores.len()),
    }
}

fn aviso(
    shell: &mut AppShell,
    cx: &mut Context<AppShell>,
    tipo: ToastKind,
    titulo: &'static str,
    texto: String,
) {
    let mut toast = ToastData::new(tipo, titulo);
    if !texto.is_empty() {
        toast = toast.message(texto);
    }
    shell.push_toast(toast, cx);
}

fn texto_error(e: &presets::Error) -> &'static str {
    match e {
        presets::Error::Io(_) => t!("presets.error_archivo"),
        presets::Error::Grande => t!("presets.error_grande"),
        presets::Error::FormatoNuevo(_) => t!("presets.error_nuevo"),
        presets::Error::Toml(_) | presets::Error::SinNombre | presets::Error::Vacio => {
            t!("presets.error_no_es")
        }
    }
}

fn guardar_actual(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    let nombre = presets::limpiar_nombre(&cx.global::<SettingsUiState>().preset_nombre);
    if nombre.is_empty() {
        aviso(
            shell,
            cx,
            ToastKind::Warn,
            t!("presets.seccion"),
            t!("presets.falta_nombre").to_owned(),
        );
        return;
    }
    let (p, carpeta) = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        (Propio::de_ajustes(&nombre, &s), presets::carpeta(&s))
    };
    match presets::guardar(&carpeta, &p) {
        Ok(ruta) => {
            tracing::info!(
                "settings: preset saved ({} settings) as {:?}",
                p.valores.len(),
                ruta.file_name()
            );
            let state = cx.global_mut::<SettingsUiState>();
            state.preset_nombre.clear();
            state.presets = None;
            aviso(
                shell,
                cx,
                ToastKind::Success,
                t!("presets.guardado"),
                t!("presets.listo_msg", name = nombre),
            );
        }
        Err(e) => {
            tracing::warn!("settings: could not save the preset: {e}");
            aviso(
                shell,
                cx,
                ToastKind::Danger,
                t!("presets.error"),
                texto_error(&e).to_owned(),
            );
        }
    }
}

fn importar(cx: &mut Context<AppShell>) {
    let rx = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: None,
    });
    cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
        let Ok(Ok(Some(mut rutas))) = rx.await else {
            return;
        };
        let Some(origen) = rutas.pop() else {
            return;
        };
        let _ = this.update(cx, |shell, cx| {
            let carpeta = {
                let s = shell
                    .backend
                    .settings()
                    .lock()
                    .unwrap_or_else(|p| p.into_inner());
                presets::carpeta(&s)
            };
            match presets::importar(&carpeta, &origen) {
                Ok((_, p, saltados)) => {
                    tracing::info!(
                        "settings: preset imported ({} settings, {saltados} skipped)",
                        p.valores.len()
                    );
                    cx.global_mut::<SettingsUiState>().presets = None;
                    let mut texto = t!("presets.listo_msg", name = p.nombre);
                    if saltados > 0 {
                        texto.push(' ');
                        texto.push_str(&t!("presets.saltados", n = saltados));
                    }
                    aviso(
                        shell,
                        cx,
                        ToastKind::Success,
                        t!("presets.importado"),
                        texto,
                    );
                }
                Err(e) => {
                    tracing::warn!("settings: preset not imported: {e}");
                    aviso(
                        shell,
                        cx,
                        ToastKind::Danger,
                        t!("presets.error"),
                        texto_error(&e).to_owned(),
                    );
                }
            }
            cx.notify();
        });
    })
    .detach();
}

fn exportar(p: Propio, cx: &mut Context<AppShell>) {
    let carpeta = dirs_documentos();
    let sugerido = format!(
        "{}.toml",
        p.nombre
            .replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "-")
    );
    let rx = cx.prompt_for_new_path(&carpeta, Some(&sugerido));
    cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
        let Ok(Ok(Some(destino))) = rx.await else {
            return;
        };
        let r = presets::exportar(&p, &destino);
        let _ = this.update(cx, |shell, cx| {
            match r {
                Ok(()) => {
                    tracing::info!("settings: preset exported");
                    aviso(
                        shell,
                        cx,
                        ToastKind::Success,
                        t!("presets.exportado"),
                        p.nombre.clone(),
                    );
                }
                Err(e) => {
                    tracing::warn!("settings: preset not exported: {e}");
                    aviso(
                        shell,
                        cx,
                        ToastKind::Danger,
                        t!("presets.error"),
                        texto_error(&e).to_owned(),
                    );
                }
            }
            cx.notify();
        });
    })
    .detach();
}

/// Where the export dialog opens: the user's Documents folder, or their home.
fn dirs_documentos() -> PathBuf {
    let casa = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let docs = casa.join("Documents");
    if docs.is_dir() {
        docs
    } else {
        casa
    }
}

/// Settings › Stream › "Your presets".
pub(crate) fn seccion(shell: &mut AppShell, cx: &mut Context<AppShell>) -> Section {
    let (carpeta, guardados) = lista(shell, cx);
    let (nombre, foco, confirmar) = {
        let state = cx.global::<SettingsUiState>();
        (
            state.preset_nombre.clone(),
            state.preset_focus.clone(),
            state.preset_borrar.clone(),
        )
    };
    let en_uso: Vec<bool> = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        guardados.iter().map(|(_, p)| p.coincide(&s)).collect()
    };

    let mut sec = Section::new(t!("presets.seccion"));
    let tags = "preset presets guardar save importar import exportar export compartir share perfil profile";
    let crear = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(
            TextField::new("preset-nombre")
                .value(nombre.clone())
                .placeholder(t!("presets.nombre_placeholder"))
                .width(240.0)
                .focus_handle(foco)
                .on_change(|v: &gpui::SharedString, _w, cx| {
                    let v: String = (&**v).to_string();
                    mutate_state(cx, move |s| s.preset_nombre = v);
                }),
        )
        .child(
            Button::new("preset-guardar", t!("presets.guardar_boton"))
                .variant(ButtonVariant::Primary)
                .disabled(presets::limpiar_nombre(&nombre).is_empty())
                .on_click(|_: &gpui::ClickEvent, _w, cx| {
                    update_shell(cx, |shell, cx| {
                        guardar_actual(shell, cx);
                        cx.notify();
                    });
                }),
        )
        .child(
            Button::new("preset-importar", t!("presets.importar"))
                .variant(ButtonVariant::Ghost)
                .on_click(|_: &gpui::ClickEvent, _w, cx| {
                    update_shell(cx, |_, cx| importar(cx));
                }),
        );
    sec.push(custom_row(
        t!("presets.guardar"),
        Some(t!("presets.guardar_desc")),
        tags,
        true,
        div()
            .flex()
            .flex_col()
            .gap(px(theme::SP_2))
            .child(super::label_col(
                t!("presets.guardar"),
                Some(t!("presets.guardar_desc")),
            ))
            .child(crear)
            .into_any_element(),
    ));

    if guardados.is_empty() {
        sec.push(super::info_row(t!("presets.ninguno"), tags));
        return sec;
    }
    for (i, ((ruta, p), usado)) in guardados.into_iter().zip(en_uso).enumerate() {
        let pidiendo = confirmar.as_ref() == Some(&ruta);
        let (nombre, linea) = (p.nombre.clone(), resumen(&p));
        sec.push(custom_row(
            &nombre,
            Some(&linea),
            tags,
            true,
            fila_preset(i, ruta, p, usado, pidiendo, carpeta.clone()),
        ));
    }
    sec
}

fn fila_preset(
    i: usize,
    ruta: PathBuf,
    p: Propio,
    usado: bool,
    pidiendo: bool,
    carpeta: PathBuf,
) -> AnyElement {
    let id = |que: &str| gpui::ElementId::Name(format!("preset-{que}-{i}").into());
    let texto = div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .min_w_0()
        .flex_1()
        .child(
            div()
                .text_size(px(theme::SIZE_BODY))
                .font_weight(FontWeight(theme::WEIGHT_TITLE))
                .text_color(theme::text_primary())
                .child(p.nombre.clone()),
        )
        .child(
            div()
                .text_size(px(13.0))
                .text_color(theme::text_secondary())
                .child(resumen(&p)),
        );
    let usar = {
        let p = p.clone();
        Button::new(
            id("usar"),
            if usado {
                t!("presets.en_uso")
            } else {
                t!("presets.usar")
            },
        )
        .variant(if usado {
            ButtonVariant::Ghost
        } else {
            ButtonVariant::Primary
        })
        .disabled(usado)
        .on_click(move |_: &gpui::ClickEvent, _w, cx| {
            let p = p.clone();
            let nombre = p.nombre.clone();
            commit_setting(cx, move |s| {
                let n = p.aplicar(s);
                crate::plus::aplicar_nitidez(s);
                tracing::info!("settings: preset applied ({n} settings)");
            });
            update_shell(cx, move |shell, cx| {
                aviso(
                    shell,
                    cx,
                    ToastKind::Success,
                    t!("presets.aplicado"),
                    nombre,
                );
            });
        })
    };
    let exportar_btn = {
        let p = p.clone();
        Button::new(id("exportar"), t!("presets.exportar"))
            .variant(ButtonVariant::Ghost)
            .on_click(move |_: &gpui::ClickEvent, _w, cx| {
                let p = p.clone();
                update_shell(cx, move |_, cx| exportar(p, cx));
            })
    };
    let borrar = Button::new(
        id("borrar"),
        if pidiendo {
            t!("presets.borrar_seguro")
        } else {
            t!("presets.borrar")
        },
    )
    .variant(if pidiendo {
        ButtonVariant::Danger
    } else {
        ButtonVariant::Ghost
    })
    .on_click(move |_: &gpui::ClickEvent, _w, cx| {
        if !pidiendo {
            // First click: ask again on the same button.
            let ruta = ruta.clone();
            mutate_state(cx, move |s| s.preset_borrar = Some(ruta));
            return;
        }
        let ruta = ruta.clone();
        let carpeta = carpeta.clone();
        update_shell(cx, move |shell, cx| {
            match presets::borrar(&carpeta, &ruta) {
                Ok(()) => {
                    tracing::info!("settings: preset deleted");
                    aviso(
                        shell,
                        cx,
                        ToastKind::Info,
                        t!("presets.borrado"),
                        String::new(),
                    );
                }
                Err(e) => {
                    tracing::warn!("settings: could not delete the preset: {e}");
                    aviso(
                        shell,
                        cx,
                        ToastKind::Danger,
                        t!("presets.error"),
                        texto_error(&e).to_owned(),
                    );
                }
            }
            let state = cx.global_mut::<SettingsUiState>();
            state.preset_borrar = None;
            state.presets = None;
            cx.notify();
        });
    });
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(theme::SP_3))
        .child(texto)
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .flex_shrink_0()
                .child(usar)
                .child(exportar_btn)
                .child(borrar),
        )
        .into_any_element()
}
