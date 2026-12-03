//! Extra (rediseño): Ajustes › Apariencia, «Personalizar». La vista previa de Inicio, los temas
//! (los 15 y los de la comunidad), el fondo (con «Tu imagen…»), el orden de Inicio con el
//! principal, qué se ve en Inicio y el tamaño de las tarjetas.
//!
//! Todo se guarda en el perfil y se ve al instante: el tema y el fondo son atómicos que se leen
//! al dibujar (ver [`crate::theme`] y [`crate::fondos`]).

use chiaki_i18n::t;
use chiaki_settings::settings::Settings;
use gpui::{
    div, img, prelude::FluentBuilder as _, px, AnyElement, App, AsyncApp, Context, FontWeight,
    InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _, PathPromptOptions,
    SharedString, StatefulInteractiveElement as _, Styled, StyledImage as _, WeakEntity,
};

use crate::app::AppShell;
use crate::components::{Button, ButtonVariant, TextField, ToastData, ToastKind};
use crate::dispositivos::{self, Dispositivo};
use crate::icons;
use crate::openverse::{Busqueda, Estado, Resultado};
use crate::pages::portada::Tamano;
use crate::theme;

use super::{
    custom_row, label_col, mutate_state, toggle_row_with, update_shell, Section, SettingsUiState,
};

/// Guarda desde un botón y vuelve a dibujar.
fn guardar(shell: &mut AppShell, cx: &mut Context<AppShell>, f: impl FnOnce(&mut Settings)) {
    let r = shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .update(f);
    if let Err(e) = r {
        tracing::warn!("settings: could not save: {e}");
    }
    cx.notify();
}

/// Las secciones de «Personalizar», en el orden de la maqueta.
pub(super) fn sections(shell: &mut AppShell, cx: &mut Context<AppShell>) -> Vec<Section> {
    let todos = dispositivos::todos(shell, cx);
    vec![
        vista_previa(&todos),
        temas(cx),
        fondos(cx),
        orden(shell, &todos, cx),
        que_se_ve(shell),
        tamano(shell, cx),
    ]
}

// ---------------------------------------------------------------------------
// Vista previa
// ---------------------------------------------------------------------------

fn vista_previa(todos: &[Dispositivo]) -> Section {
    let principal = todos.first();
    let mut fondo = div()
        .relative()
        .h(px(300.0))
        .w_full()
        .rounded(px(18.0))
        .overflow_hidden()
        .bg(theme::bg())
        .border_1()
        .border_color(theme::hairline());
    if let Some((imagen, opacidad)) = crate::fondos::imagen() {
        fondo = fondo.child(
            img(imagen)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Cover)
                .opacity(opacidad),
        );
    }
    let (estado, nombre, linea, boton) = match principal {
        Some(d) => (
            d.estado().1.to_owned(),
            d.nombre(),
            d.linea(),
            d.boton().texto(),
        ),
        None => (
            String::new(),
            t!("personalizar.previa_vacia").to_owned(),
            t!("inicio.resumen_vacio").to_owned(),
            t!("agregar.titulo"),
        ),
    };
    let chips: Vec<AnyElement> = todos
        .iter()
        .take(4)
        .enumerate()
        .map(|(i, d)| {
            div()
                .flex()
                .items_center()
                .gap(px(theme::SP_2))
                .h(px(36.0))
                .px(px(14.0))
                .rounded(px(12.0))
                .bg(theme::surface())
                .border_2()
                .border_color(if i == 0 {
                    theme::accent()
                } else {
                    theme::hairline()
                })
                .font_weight(FontWeight(600.0))
                .text_color(theme::text_primary())
                .child(crate::pages::portada::icono(d, 14.0))
                .child(d.nombre())
                .into_any_element()
        })
        .collect();
    // Como en la maqueta: el velo oscuro a la izquierda para que se lea el texto.
    let velo = div()
        .absolute()
        .inset_0()
        .bg(gpui::linear_gradient(
            90.0,
            gpui::linear_color_stop(theme::sidebar().opacity(0.9), 0.35),
            gpui::linear_color_stop(theme::sidebar().opacity(0.0), 0.8),
        ));
    let panel = div()
        .absolute()
        .left(px(30.0))
        .bottom(px(26.0))
        .right(px(theme::SP_4))
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_size(px(theme::SIZE_CAPTION))
                .font_weight(FontWeight(theme::WEIGHT_HEADLINE))
                .text_color(theme::accent_soft())
                .child(if estado.is_empty() {
                    t!("personalizar.principal").to_owned()
                } else {
                    format!("{} · {estado}", t!("personalizar.principal"))
                }),
        )
        .child(
            div()
                .text_size(px(40.0))
                .line_height(px(40.0))
                .font_family(theme::FONT_DISPLAY)
                .font_weight(FontWeight(theme::WEIGHT_DISPLAY))
                .text_color(theme::text_primary())
                .child(nombre),
        )
        .child(
            div()
                .text_size(px(theme::SIZE_CAPTION))
                .text_color(theme::text_secondary())
                .child(linea),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(theme::SP_2))
                .child(
                    div()
                        .px(px(14.0))
                        .py(px(6.0))
                        .rounded(px(theme::RADIUS_MD))
                        .bg(theme::accent())
                        .text_color(theme::accent_text())
                        .font_weight(FontWeight(700.0))
                        .text_size(px(16.0))
                        .child(boton),
                )
                .children(chips),
        );
    let mut sec = Section::new(t!("personalizar.previa"));
    sec.suelta();
    sec.push(custom_row(
        t!("personalizar.previa"),
        None,
        "vista previa preview inicio home",
        true,
        fondo.child(velo).child(panel).into_any_element(),
    ));
    sec
}

// ---------------------------------------------------------------------------
// Temas
// ---------------------------------------------------------------------------

fn temas(cx: &mut Context<AppShell>) -> Section {
    let actual = theme::actual().id;
    let lista = theme::paletas();
    let muestras: Vec<AnyElement> = lista
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let id = p.id;
            let elegido = id == actual;
            // Como en la maqueta: una tarjeta con la muestra (barra · superficie con el acento ·
            // color suave) y el nombre debajo.
            div()
                .id(("personalizar-tema", i))
                .tab_index(0)
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(theme::SP_2))
                .p(px(theme::SP_2))
                .rounded(px(14.0))
                .bg(theme::surface())
                .cursor_pointer()
                .border_2()
                .border_color(if elegido {
                    theme::accent()
                } else {
                    theme::hairline()
                })
                .hover(|s| s.bg(theme::surface2()))
                .focus(|s| s.border_color(theme::text_primary()))
                .on_click(cx.listener(move |shell, _, _, cx| {
                    theme::usar(id);
                    guardar(shell, cx, |s| s.set_plus_tema(id.to_owned()));
                }))
                // La muestra va con los colores de ese tema (no los del tema en uso).
                .child(
                    div()
                        .h(px(54.0))
                        .rounded(px(9.0))
                        .overflow_hidden()
                        .bg(p.bg)
                        .flex()
                        .child(div().flex_1().h_full().bg(p.sidebar))
                        .child(
                            div()
                                .flex_none()
                                .w(gpui::relative(0.5))
                                .h_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(p.surface2)
                                .child(div().w(px(34.0)).h(px(16.0)).rounded(px(5.0)).bg(p.accent)),
                        )
                        .child(div().flex_1().h_full().bg(p.accent_soft)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px(px(4.0))
                        .pb(px(2.0))
                        .font_weight(FontWeight(600.0))
                        .text_color(if elegido {
                            theme::text_primary()
                        } else {
                            theme::text_secondary()
                        })
                        .when(elegido, |el| {
                            el.child(icons::icon(icons::paths::CHECK, 12.0, theme::accent_soft()))
                        })
                        .child(p.nombre_visible()),
                )
                .into_any_element()
        })
        .collect();
    let nombre = lista
        .iter()
        .find(|p| p.id == actual)
        .map_or("", |p| p.nombre_visible());
    let columnas = crate::pages::columnas(crate::pages::ancho_contenido_anotado(), 150.0, 12.0);
    let mut sec = Section::new(t!("personalizar.tema"));
    sec.suelta();
    sec.push(custom_row(
        t!("settings.extras.theme"),
        Some(t!("settings.extras.theme_desc")),
        "tema color colores apariencia theme paleta vice azulejo colour palette appearance comunidad community",
        true,
        div()
            .flex()
            .flex_col()
            .gap(px(theme::SP_3))
            .child(
                div()
                    .text_size(px(theme::SIZE_CAPTION))
                    .text_color(theme::text_secondary())
                    .child(t!("personalizar.tema_resumen", n = lista.len(), nombre = nombre)),
            )
            .child(div().grid().grid_cols(columnas).gap(px(12.0)).children(muestras))
            // Extra: el editor de paletas, que parte del tema elegido.
            .child(
                div().flex().child(
                    Button::new("personalizar-tema-editor", t!("editor_tema.personalizar"))
                        .icono(icons::paths::EDIT)
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(|shell, _, _, cx| {
                            crate::pages::editor_tema::abrir(shell, cx)
                        })),
                ),
            )
            .into_any_element(),
    ));
    sec
}

// ---------------------------------------------------------------------------
// Fondo
// ---------------------------------------------------------------------------

fn fondos(cx: &mut Context<AppShell>) -> Section {
    let actual = crate::fondos::actual().id;
    let hay_propia = crate::fondos::propia().is_some();
    let mut tarjetas: Vec<AnyElement> = Vec::new();
    for (i, f) in crate::fondos::todos().into_iter().enumerate() {
        let id = f.id;
        let elegido = id == actual;
        let propia = id == crate::fondos::PROPIO;
        let mut muestra = div()
            .relative()
            .h(px(72.0))
            .w_full()
            .rounded(px(theme::RADIUS_SM))
            .overflow_hidden()
            .bg(theme::bg())
            .border_1()
            .border_color(theme::hairline())
            .flex()
            .items_center()
            .justify_center();
        match crate::fondos::vista(f) {
            Some((imagen, opacidad)) => {
                muestra = muestra.child(
                    img(imagen)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                        .opacity(opacidad),
                );
            }
            None if propia => {
                muestra = muestra.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_size(px(theme::SIZE_CAPTION))
                        .text_color(theme::accent_soft())
                        .child(icons::icon(icons::paths::PLUS, 14.0, theme::accent_soft()))
                        .child(t!("personalizar.elegir_archivo")),
                );
            }
            None => {
                muestra = muestra.child(
                    div()
                        .text_size(px(theme::SIZE_CAPTION))
                        .text_color(theme::text_secondary())
                        .child(t!("personalizar.liso")),
                );
            }
        }
        let nota: SharedString = if propia {
            // Extra: found on Openverse: who made it and the license.
            match crate::fondos::credito_propia() {
                Some(c) if hay_propia => c.texto().into(),
                _ => t!("personalizar.propia_nota").into(),
            }
        } else if id == crate::fondos::SEGUN_TEMA {
            t!("personalizar.segun_tema_nota").into()
        } else if id == "ninguno" {
            t!("personalizar.ninguno_nota").into()
        } else if let Some(foto) = &f.galeria {
            // Extra: who made the gallery picture, and its license.
            foto.credito().into()
        } else if id == crate::fondos::ULTIMO {
            t!("galeria.ultimo_nota").into()
        } else if let Some(d) = &f.de_extension {
            // Extra (extensiones): de qué extensión viene.
            let cargadas = chiaki_extensiones::cargadas();
            let nombre = cargadas
                .buscar(d.extension)
                .map_or(d.extension, |e| e.nombre(chiaki_i18n::actual().id));
            t!("extensiones.de", name = nombre).into()
        } else {
            t!("personalizar.incluido").into()
        };
        tarjetas.push(
            div()
                .id(("personalizar-fondo", i))
                .tab_index(0)
                .w(px(150.0))
                .flex()
                .flex_col()
                .gap_1()
                .p(px(6.0))
                .rounded(px(theme::RADIUS_MD))
                .cursor_pointer()
                .border_2()
                .border_color(if elegido {
                    theme::accent()
                } else {
                    gpui::transparent_black()
                })
                .hover(|s| s.bg(theme::surface2()))
                .focus(|s| s.border_color(theme::text_primary()))
                .on_click(cx.listener(move |shell, _, _, cx| {
                    if propia && !hay_propia {
                        elegir_imagen(shell, cx);
                    } else {
                        crate::fondos::usar(id);
                        guardar(shell, cx, |s| s.set_plus_fondo(id.to_owned()));
                        bajar_elegido(cx);
                    }
                }))
                .child(muestra)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_size(px(theme::SIZE_CAPTION))
                        .text_color(theme::text_primary())
                        .when(elegido, |el| {
                            el.child(icons::icon(icons::paths::CHECK, 12.0, theme::accent_soft()))
                        })
                        .child(f.nombre_visible()),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme::text_secondary())
                        .child(nota),
                )
                .into_any_element(),
        );
    }
    let mut cuerpo = div().flex().flex_col().gap(px(theme::SP_3)).child(
        div()
            .flex()
            .flex_wrap()
            .gap(px(theme::SP_2))
            .children(tarjetas),
    );
    if hay_propia {
        cuerpo = cuerpo.child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(theme::SP_2))
                .child(
                    Button::new(
                        "personalizar-fondo-cambiar",
                        t!("personalizar.cambiar_imagen"),
                    )
                    .variant(ButtonVariant::Ghost)
                    .on_click(cx.listener(|shell, _, _, cx| elegir_imagen(shell, cx))),
                )
                .when_some(crate::fondos::credito_propia(), |el, c| {
                    let fuente = c.fuente;
                    el.child(
                        Button::new("personalizar-fondo-fuente", t!("openverse.fuente"))
                            .variant(ButtonVariant::Ghost)
                            .on_click(move |_: &gpui::ClickEvent, _w, cx| cx.open_url(&fuente)),
                    )
                })
                .child(
                    div()
                        .text_size(px(theme::SIZE_CAPTION))
                        .text_color(theme::text_secondary())
                        .child(t!("personalizar.limites")),
                ),
        );
    } else {
        cuerpo = cuerpo.child(
            div()
                .text_size(px(theme::SIZE_CAPTION))
                .text_color(theme::text_secondary())
                .child(t!("personalizar.limites")),
        );
    }
    let mut sec = Section::new(t!("personalizar.fondo"));
    sec.push(custom_row(
        t!("settings.extras.background"),
        Some(t!("settings.extras.background_desc")),
        "fondo inicio imagen pantalla wallpaper background home tema theme galeria gallery foto photo propia own image png jpg",
        true,
        cuerpo.into_any_element(),
    ));
    sec.push(custom_row(
        t!("openverse.titulo"),
        Some(t!("openverse.desc")),
        "openverse buscar search internet fotos photos fondo wallpaper background cc0 dominio publico public domain pixel arcade",
        true,
        openverse(cx),
    ));
    sec
}

/// Extra: a gallery picture is downloaded when it's chosen (its preview shows meanwhile); if the
/// download fails, the user hears it.
fn bajar_elegido(cx: &mut Context<AppShell>) {
    let Some(tarea) = crate::fondos::asegurar(true, cx) else {
        return;
    };
    cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
        if tarea.await.is_err() {
            let _ = this.update(cx, |shell, cx| {
                shell.push_toast(
                    ToastData::new(ToastKind::Danger, t!("galeria.no_bajo"))
                        .message(t!("galeria.no_bajo_desc")),
                    cx,
                );
            });
        }
    })
    .detach();
}

/// «Tu imagen…»: elige un PNG o JPG, lo comprueba con los límites de los temas de la comunidad
/// y guarda una copia en la carpeta de datos (así no depende de dónde estaba el original).
fn elegir_imagen(_shell: &mut AppShell, cx: &mut Context<AppShell>) {
    let rx = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some(t!("personalizar.elegir_prompt").into()),
    });
    cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
        let Ok(Ok(Some(mut rutas))) = rx.await else {
            return;
        };
        let Some(origen) = rutas.pop() else {
            return;
        };
        let perfil = this
            .read_with(cx, |shell, _| {
                shell
                    .backend
                    .settings()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .current_profile()
            })
            .unwrap_or_default();
        let resultado = cx
            .background_executor()
            .spawn(async move { crate::fondos::copiar_propia(&origen, &perfil) })
            .await;
        let _ = this.update(cx, |shell, cx| match resultado {
            Ok(nombre) => {
                crate::fondos::usar_propia(&nombre);
                crate::fondos::usar_credito("");
                crate::fondos::usar(crate::fondos::PROPIO);
                guardar(shell, cx, |s| {
                    s.set_plus_fondo_propio(nombre.clone());
                    s.set_plus_fondo_propio_credito(String::new());
                    s.set_plus_fondo(crate::fondos::PROPIO.to_owned());
                });
                tracing::info!("settings: custom home background saved");
                shell.push_toast(
                    ToastData::new(ToastKind::Success, t!("personalizar.imagen_lista")),
                    cx,
                );
            }
            Err(e) => {
                tracing::warn!("settings: custom home background rejected: {e}");
                shell.push_toast(
                    ToastData::new(ToastKind::Danger, t!("personalizar.imagen_no"))
                        .message(e.texto()),
                    cx,
                );
            }
        });
    })
    .detach();
}

// ---------------------------------------------------------------------------
// Extra: Openverse search
// ---------------------------------------------------------------------------

/// The quick searches under the field: their label and what is searched (in English, where
/// Openverse finds the most).
const IDEAS: [(&str, &str); 6] = [
    ("openverse.idea_pixel", "pixel art"),
    ("openverse.idea_arcade", "arcade"),
    ("openverse.idea_espacio", "nebula"),
    ("openverse.idea_ciudad", "city night"),
    ("openverse.idea_aurora", "aurora"),
    ("openverse.idea_montanas", "mountains"),
];

fn nota(texto: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_size(px(theme::SIZE_CAPTION))
        .text_color(theme::text_secondary())
        .child(texto.into())
}

/// "Search Openverse": the field, the quick searches, the notice and the results.
fn openverse(cx: &mut Context<AppShell>) -> AnyElement {
    let s = cx.global::<SettingsUiState>();
    let (texto, foco) = (s.openverse_texto.clone(), s.openverse_focus.clone());
    let b = &s.openverse;
    let (estado, eligiendo, hay_mas) = (b.estado, b.eligiendo.clone(), b.hay_mas());
    let resultados: Vec<(Resultado, Option<Option<std::path::PathBuf>>)> = b
        .resultados
        .iter()
        .map(|r| (r.clone(), b.miniaturas.get(&r.id).cloned()))
        .collect();
    let buscando = estado == Estado::Buscando;

    let campo = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(
            TextField::new("openverse-texto")
                .icono(icons::paths::SEARCH)
                .value(texto.clone())
                .placeholder(t!("openverse.placeholder"))
                .width(300.0)
                .focus_handle(foco)
                .on_change(|v: &SharedString, _w, cx| {
                    let v = v.to_string();
                    mutate_state(cx, move |s| s.openverse_texto = v);
                })
                .on_enter(|_w, cx| buscar_openverse(false, cx)),
        )
        .child(
            Button::new("openverse-buscar", t!("openverse.buscar"))
                .variant(ButtonVariant::Primary)
                .disabled(texto.trim().is_empty() || buscando)
                .on_click(|_: &gpui::ClickEvent, _w, cx| buscar_openverse(false, cx)),
        );
    let mut ideas = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_1()
        .child(nota(t!("openverse.ideas")));
    for (i, (clave, consulta)) in IDEAS.into_iter().enumerate() {
        ideas = ideas.child(
            Button::new(("openverse-idea", i), chiaki_i18n::t(clave))
                .variant(ButtonVariant::Ghost)
                .disabled(buscando)
                .on_click(move |_: &gpui::ClickEvent, _w, cx| {
                    mutate_state(cx, move |s| s.openverse_texto = consulta.to_owned());
                    buscar_openverse(false, cx);
                }),
        );
    }

    let mut tarjetas: Vec<AnyElement> = Vec::new();
    for (i, (r, miniatura)) in resultados.into_iter().enumerate() {
        let bajando = eligiendo.as_deref() == Some(r.id.as_str());
        let mut muestra = div()
            .relative()
            .h(px(72.0))
            .w_full()
            .rounded(px(theme::RADIUS_SM))
            .overflow_hidden()
            .bg(theme::bg())
            .border_1()
            .border_color(theme::hairline())
            .flex()
            .items_center()
            .justify_center();
        match miniatura {
            Some(Some(ruta)) => {
                muestra = muestra.child(
                    img(ruta)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                        .opacity(if bajando { 0.35 } else { 1.0 }),
                );
            }
            Some(None) => muestra = muestra.child(nota(t!("openverse.sin_vista"))),
            None => {}
        }
        if bajando {
            muestra = muestra.child(
                div()
                    .text_size(px(theme::SIZE_CAPTION))
                    .text_color(theme::accent_soft())
                    .child(t!("openverse.bajando")),
            );
        }
        let credito = r.credito().texto();
        let titulo = if r.titulo.is_empty() {
            credito.clone()
        } else {
            r.titulo.clone()
        };
        let ocupado = eligiendo.is_some();
        tarjetas.push(
            div()
                .id(("openverse-resultado", i))
                .tab_index(0)
                .w(px(150.0))
                .flex()
                .flex_col()
                .gap_1()
                .p(px(6.0))
                .rounded(px(theme::RADIUS_MD))
                .when(!ocupado, |el| el.cursor_pointer())
                .border_2()
                .border_color(gpui::transparent_black())
                .hover(|s| s.bg(theme::surface2()))
                .focus(|s| s.border_color(theme::text_primary()))
                .on_click(move |_: &gpui::ClickEvent, _w, cx| elegir_openverse(r.clone(), cx))
                .child(muestra)
                .child(
                    div()
                        .text_size(px(theme::SIZE_CAPTION))
                        .text_color(theme::text_primary())
                        .truncate()
                        .child(titulo),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme::text_secondary())
                        .truncate()
                        .child(credito),
                )
                .into_any_element(),
        );
    }

    let mut cuerpo = div()
        .flex()
        .flex_col()
        .gap(px(theme::SP_2))
        .child(label_col(t!("openverse.titulo"), Some(t!("openverse.desc"))))
        .child(campo)
        .child(ideas)
        .child(nota(t!("openverse.aviso")));
    if !chiaki_i18n::actual().id.starts_with("en") {
        cuerpo = cuerpo.child(nota(t!("openverse.consejo")));
    }
    match estado {
        Estado::Buscando => cuerpo = cuerpo.child(nota(t!("openverse.buscando"))),
        Estado::Fallo => cuerpo = cuerpo.child(nota(t!("openverse.fallo"))),
        Estado::Listo if tarjetas.is_empty() => cuerpo = cuerpo.child(nota(t!("openverse.nada"))),
        _ => {}
    }
    cuerpo
        .when(!tarjetas.is_empty(), |el| {
            el.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(theme::SP_2))
                    .children(tarjetas),
            )
        })
        .when(hay_mas, |el| {
            el.child(
                div().child(
                    Button::new("openverse-mas", t!("openverse.mas"))
                        .variant(ButtonVariant::Ghost)
                        .on_click(|_: &gpui::ClickEvent, _w, cx| buscar_openverse(true, cx)),
                ),
            )
        })
        .into_any_element()
}

/// Extra: searches `texto` as if it had been typed (the capture mode's `openverse` screen).
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn buscar_en_openverse(texto: &str, cx: &mut App) {
    let texto = texto.to_owned();
    mutate_state(cx, move |s| s.openverse_texto = texto);
    buscar_openverse(false, cx);
}

/// Searches what's in the field (or, with `mas`, the next page of the search on screen). The
/// thumbnails come after the results, four at a time.
fn buscar_openverse(mas: bool, cx: &mut App) {
    let pedido = {
        let s = cx.global_mut::<SettingsUiState>();
        let texto = if mas {
            s.openverse.texto.clone()
        } else {
            s.openverse_texto.trim().to_owned()
        };
        let b = &mut s.openverse;
        if texto.is_empty() || b.estado == Estado::Buscando || (mas && !b.hay_mas()) {
            None
        } else {
            if !mas {
                // A new search: what was on screen goes, and late answers to it are dropped.
                *b = Busqueda {
                    vez: b.vez + 1,
                    eligiendo: b.eligiendo.take(),
                    texto: texto.clone(),
                    ..Default::default()
                };
            }
            b.estado = Estado::Buscando;
            Some((texto, b.pagina + 1, b.vez))
        }
    };
    let Some((texto, pagina, vez)) = pedido else {
        return;
    };
    tracing::info!("settings: searching Openverse (page {pagina})");
    cx.refresh_windows();
    let tarea = cx
        .background_executor()
        .spawn(async move { crate::openverse::buscar(&texto, pagina) });
    cx.spawn(async move |cx: &mut AsyncApp| {
        let respuesta = tarea.await;
        let nuevos = cx
            .update(|cx| {
                let b = &mut cx.global_mut::<SettingsUiState>().openverse;
                if b.vez != vez {
                    return Vec::new();
                }
                let nuevos = match respuesta {
                    Ok(p) => {
                        let antes = b.resultados.len();
                        b.sumar(pagina, p);
                        b.resultados[antes..].to_vec()
                    }
                    Err(e) => {
                        tracing::warn!("settings: the Openverse search failed: {e}");
                        b.estado = Estado::Fallo;
                        Vec::new()
                    }
                };
                cx.refresh_windows();
                nuevos
            })
            .unwrap_or_default();
        for grupo in nuevos.chunks(4) {
            let tareas: Vec<_> = grupo
                .iter()
                .cloned()
                .map(|r| {
                    cx.background_executor().spawn(async move {
                        let m = crate::openverse::miniatura(&r);
                        (r.id, m)
                    })
                })
                .collect();
            for tarea in tareas {
                let (id, miniatura) = tarea.await;
                if let Err(e) = &miniatura {
                    tracing::debug!("settings: an Openverse thumbnail failed: {e}");
                }
                let sigue = cx
                    .update(|cx| {
                        let b = &mut cx.global_mut::<SettingsUiState>().openverse;
                        if b.vez != vez {
                            return false;
                        }
                        b.miniaturas.insert(id, miniatura.ok());
                        cx.refresh_windows();
                        true
                    })
                    .unwrap_or(false);
                if !sigue {
                    return;
                }
            }
        }
    })
    .detach();
}

/// Downloads `r`, crops it for Home and makes it «Your image», with its credit.
fn elegir_openverse(r: Resultado, cx: &mut App) {
    {
        let b = &mut cx.global_mut::<SettingsUiState>().openverse;
        if b.eligiendo.is_some() {
            return;
        }
        b.eligiendo = Some(r.id.clone());
    }
    update_shell(cx, move |shell, cx| {
        let perfil = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .current_profile();
        let para_bajar = r.clone();
        let tarea = cx
            .background_executor()
            .spawn(async move { crate::openverse::usar(&para_bajar, &perfil) });
        cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
            let resultado = tarea.await;
            let _ = this.update(cx, |shell, cx| {
                cx.global_mut::<SettingsUiState>().openverse.eligiendo = None;
                match resultado {
                    Ok(nombre) => {
                        let credito = r.credito().guardar();
                        crate::fondos::usar_propia(&nombre);
                        crate::fondos::usar_credito(&credito);
                        crate::fondos::usar(crate::fondos::PROPIO);
                        guardar(shell, cx, |s| {
                            s.set_plus_fondo_propio(nombre.clone());
                            s.set_plus_fondo_propio_credito(credito);
                            s.set_plus_fondo(crate::fondos::PROPIO.to_owned());
                        });
                        tracing::info!("settings: home background from Openverse saved");
                        shell.push_toast(
                            ToastData::new(ToastKind::Success, t!("openverse.listo")),
                            cx,
                        );
                    }
                    Err(e) => {
                        tracing::warn!("settings: the Openverse picture can't be used: {e}");
                        shell.push_toast(
                            ToastData::new(ToastKind::Danger, t!("openverse.no_sirve"))
                                .message(t!("openverse.no_sirve_desc")),
                            cx,
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    });
}


// ---------------------------------------------------------------------------
// Orden en Inicio
// ---------------------------------------------------------------------------

/// El orden nuevo al mover `id` un puesto (`-1` sube, `1` baja). El principal no se mueve
/// (siempre va primero); los guardados que ahora no están (una capturadora sin conectar) se
/// quedan detrás, para que no pierdan su sitio.
pub fn mover(
    ids: &[String],
    principal: &str,
    guardado: &[String],
    id: &str,
    paso: isize,
) -> Option<Vec<String>> {
    let mut sin_principal: Vec<String> = ids
        .iter()
        .filter(|i| i.as_str() != principal)
        .cloned()
        .collect();
    let i = sin_principal.iter().position(|x| x == id)?;
    let j = i.checked_add_signed(paso)?;
    if j >= sin_principal.len() {
        return None;
    }
    sin_principal.swap(i, j);
    sin_principal.extend(guardado.iter().filter(|g| !ids.contains(g)).cloned());
    Some(sin_principal)
}

fn orden(shell: &mut AppShell, todos: &[Dispositivo], cx: &mut Context<AppShell>) -> Section {
    let (principal, guardado) = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        (
            s.plus_inicio_principal(),
            dispositivos::leer_orden(&s.plus_inicio_orden()),
        )
    };
    // Sin principal elegido, el primero de la fila hace de principal.
    let principal_real = if todos.iter().any(|d| d.id == principal) {
        principal.clone()
    } else {
        todos.first().map(|d| d.id.clone()).unwrap_or_default()
    };
    let ids: Vec<String> = todos.iter().map(|d| d.id.clone()).collect();
    let mut sec = Section::new(t!("personalizar.orden"));
    let hay_captura = todos.iter().any(|d| d.id == dispositivos::ID_CAPTURA);
    if hay_captura && principal_real != dispositivos::ID_CAPTURA {
        sec.push(custom_row(
            t!("personalizar.captura_conectada"),
            Some(t!("personalizar.captura_conectada_desc")),
            "capturadora capture principal main",
            true,
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(theme::SP_3))
                .p(px(theme::SP_3))
                .rounded(px(theme::RADIUS_MD))
                .bg(theme::surface2())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(theme::SP_3))
                        .child(icons::icon(
                            icons::paths::CAPTURA,
                            20.0,
                            theme::accent_soft(),
                        ))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .font_weight(FontWeight(theme::WEIGHT_HEADLINE))
                                        .text_color(theme::text_primary())
                                        .child(t!("personalizar.captura_conectada")),
                                )
                                .child(
                                    div()
                                        .text_size(px(theme::SIZE_CAPTION))
                                        .text_color(theme::text_secondary())
                                        .child(t!("personalizar.captura_conectada_desc")),
                                ),
                        ),
                )
                .child(
                    Button::new(
                        "personalizar-captura-principal",
                        t!("inicio.hacer_principal"),
                    )
                    .variant(ButtonVariant::Primary)
                    .on_click(cx.listener(|shell, _, _, cx| {
                        crate::pages::portada::hacer_principal(shell, dispositivos::ID_CAPTURA, cx)
                    })),
                )
                .into_any_element(),
        ));
    }
    if todos.is_empty() {
        sec.push(super::info_row(
            t!("personalizar.orden_vacio"),
            "orden order inicio home",
        ));
    }
    let ultimo = todos.len().saturating_sub(1);
    for (puesto, d) in todos.iter().enumerate() {
        let es_principal = d.id == principal_real;
        let (_, estado) = d.estado();
        let modelo = d.modelo().unwrap_or_default();
        let detalle = if modelo.is_empty() {
            estado.to_owned()
        } else {
            format!("{modelo} · {estado}")
        };
        let id_estrella = d.id.clone();
        let (id_sube, id_baja) = (d.id.clone(), d.id.clone());
        let (ids_sube, ids_baja) = (ids.clone(), ids.clone());
        let (g_sube, g_baja) = (guardado.clone(), guardado.clone());
        let (p_sube, p_baja) = (principal_real.clone(), principal_real.clone());
        // El principal va siempre primero: no sube ni baja; el segundo no sube por encima de él.
        let puede_subir = !es_principal && puesto > 1;
        let puede_bajar = !es_principal && puesto < ultimo;
        let nombre = d.nombre();
        sec.push(custom_row(
            &nombre,
            Some(&detalle),
            "orden order principal main estrella star subir bajar up down",
            true,
            div()
                .flex()
                .items_center()
                .gap(px(theme::SP_3))
                .p(px(theme::SP_2))
                .rounded(px(theme::RADIUS_MD))
                .border_1()
                .border_color(if es_principal {
                    theme::accent()
                } else {
                    gpui::transparent_black()
                })
                .child(
                    div()
                        .w(px(20.0))
                        .text_size(px(theme::SIZE_CAPTION))
                        .text_color(theme::text_secondary())
                        .child(format!("{}", puesto + 1)),
                )
                .child(crate::pages::portada::icono(d, 28.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_color(theme::text_primary())
                                .child(nombre.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(theme::SIZE_CAPTION))
                                .text_color(theme::text_secondary())
                                .child(detalle.clone()),
                        ),
                )
                .child(
                    div()
                        .id(("personalizar-principal", puesto))
                        .tab_index(0)
                        .p(px(6.0))
                        .rounded(px(theme::RADIUS_SM))
                        .cursor_pointer()
                        .border_2()
                        .border_color(gpui::transparent_black())
                        .hover(|s| s.bg(theme::surface2()))
                        .focus(|s| s.border_color(theme::accent()))
                        .on_click(cx.listener(move |shell, _, _, cx| {
                            crate::pages::portada::hacer_principal(shell, &id_estrella, cx)
                        }))
                        .child(icons::icon(
                            icons::paths::STAR,
                            18.0,
                            if es_principal {
                                theme::accent()
                            } else {
                                theme::text_secondary()
                            },
                        ))
                        .child(
                            // Para lectores de pantalla y la búsqueda: qué hace la estrella.
                            div()
                                .w(px(0.0))
                                .h(px(0.0))
                                .overflow_hidden()
                                .child(if es_principal {
                                    t!("personalizar.es_principal")
                                } else {
                                    t!("inicio.hacer_principal")
                                }),
                        ),
                )
                .child(
                    Button::new(("personalizar-subir", puesto), "↑")
                        .variant(ButtonVariant::Ghost)
                        .disabled(!puede_subir)
                        .on_click(cx.listener(move |shell, _, _, cx| {
                            if let Some(o) = mover(&ids_sube, &p_sube, &g_sube, &id_sube, -1) {
                                guardar(shell, cx, |s| {
                                    s.set_plus_inicio_orden(dispositivos::escribir_orden(&o))
                                });
                            }
                        })),
                )
                .child(
                    Button::new(("personalizar-bajar", puesto), "↓")
                        .variant(ButtonVariant::Ghost)
                        .disabled(!puede_bajar)
                        .on_click(cx.listener(move |shell, _, _, cx| {
                            if let Some(o) = mover(&ids_baja, &p_baja, &g_baja, &id_baja, 1) {
                                guardar(shell, cx, |s| {
                                    s.set_plus_inicio_orden(dispositivos::escribir_orden(&o))
                                });
                            }
                        })),
                )
                .into_any_element(),
        ));
    }
    if todos.len() > 1 {
        let por_uso: Vec<String> = {
            let s = shell
                .backend
                .settings()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            ordenar_por_uso(&ids, &crate::recientes::lista(&s))
        };
        let mut por_nombre: Vec<(String, String)> = todos
            .iter()
            .map(|d| (d.nombre().to_lowercase(), d.id.clone()))
            .collect();
        por_nombre.sort();
        let por_nombre: Vec<String> = por_nombre.into_iter().map(|(_, id)| id).collect();
        sec.push(custom_row(
            t!("personalizar.orden_auto"),
            None,
            "orden automatico automático auto order recent reciente nombre name",
            true,
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(theme::SP_2))
                .child(
                    div()
                        .text_size(px(theme::SIZE_CAPTION))
                        .text_color(theme::text_secondary())
                        .child(t!("personalizar.orden_auto")),
                )
                .child(
                    Button::new("personalizar-orden-uso", t!("personalizar.por_uso"))
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(move |shell, _, _, cx| {
                            let o = por_uso.clone();
                            guardar(shell, cx, |s| {
                                s.set_plus_inicio_orden(dispositivos::escribir_orden(&o))
                            });
                        })),
                )
                .child(
                    Button::new("personalizar-orden-nombre", t!("personalizar.por_nombre"))
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(move |shell, _, _, cx| {
                            let o = por_nombre.clone();
                            guardar(shell, cx, |s| {
                                s.set_plus_inicio_orden(dispositivos::escribir_orden(&o))
                            });
                        })),
                )
                .into_any_element(),
        ));
    }
    sec.push(super::info_row(
        t!("personalizar.orden_desc"),
        "orden order principal main estrella star",
    ));
    sec
}

/// Los ids por uso: lo jugado hace menos primero; lo que nunca se usó, detrás y como venía.
pub fn ordenar_por_uso(ids: &[String], recientes: &[crate::recientes::Reciente]) -> Vec<String> {
    let mut lista: Vec<(usize, String)> = ids
        .iter()
        .map(|id| {
            let puesto = recientes
                .iter()
                .position(|r| &r.id == id)
                .unwrap_or(usize::MAX);
            (puesto, id.clone())
        })
        .collect();
    // Estable: los que empatan (nunca usados) quedan en su orden.
    lista.sort_by_key(|(p, _)| *p);
    lista.into_iter().map(|(_, id)| id).collect()
}

// ---------------------------------------------------------------------------
// Qué se ve en Inicio y tamaño
// ---------------------------------------------------------------------------

fn que_se_ve(shell: &AppShell) -> Section {
    let (portada, recientes, clips, ajolote) = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        (
            s.plus_inicio_portada(),
            s.plus_inicio_ultima(),
            s.plus_inicio_clips(),
            s.plus_inicio_ajolote(),
        )
    };
    let mut sec = Section::new(t!("personalizar.que_se_ve"));
    sec.push(toggle_row_with(
        "plus-inicio-portada",
        t!("personalizar.portada"),
        Some(t!("personalizar.portada_desc")),
        "portada hero grande inicio home principal main",
        true,
        portada,
        |on, s| s.set_plus_inicio_portada(on),
    ));
    sec.push(toggle_row_with(
        "plus-inicio-ultima",
        t!("personalizar.recientes_barra"),
        Some(t!("personalizar.recientes_barra_desc")),
        "recientes recent ultima última sesion sesión last session barra sidebar inicio home historial",
        true,
        recientes,
        |on, s| s.set_plus_inicio_ultima(on),
    ));
    sec.push(toggle_row_with(
        "plus-inicio-clips",
        t!("personalizar.clips_inicio"),
        Some(t!("personalizar.clips_inicio_desc")),
        "clips carpeta folder inicio home acceso shortcut grabaciones recordings",
        true,
        clips,
        |on, s| s.set_plus_inicio_clips(on),
    ));
    sec.push(toggle_row_with(
        "plus-inicio-ajolote",
        t!("personalizar.ajolote"),
        Some(t!("personalizar.ajolote_desc")),
        "ajolote axolotl mascota mascot pantallas vacias vacías empty loading carga",
        true,
        ajolote,
        |on, s| {
            crate::mascota::en_pantallas_fijar(on);
            s.set_plus_inicio_ajolote(on);
        },
    ));
    sec
}

fn tamano(shell: &AppShell, cx: &mut Context<AppShell>) -> Section {
    let actual = Tamano::de(
        &shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .plus_inicio_tamano(),
    );
    let opciones = [
        ("s", Tamano::Chico, t!("personalizar.chicas")),
        ("m", Tamano::Mediano, t!("personalizar.medianas")),
        ("l", Tamano::Grande, t!("personalizar.grandes")),
    ];
    let botones: Vec<AnyElement> = opciones
        .into_iter()
        .enumerate()
        .map(|(i, (id, t, nombre))| {
            Button::new(("personalizar-tamano", i), nombre)
                .variant(if t == actual {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Ghost
                })
                .on_click(cx.listener(move |shell, _, _, cx| {
                    guardar(shell, cx, |s| s.set_plus_inicio_tamano(id.to_owned()));
                }))
                .into_any_element()
        })
        .collect();
    let mut sec = Section::new(t!("personalizar.tamano"));
    sec.push(custom_row(
        t!("personalizar.tamano"),
        Some(t!("personalizar.tamano_desc")),
        "tamaño tamano tarjetas cards size grande chico small large tele tv",
        true,
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(theme::SP_3))
            .child(super::label_col(
                t!("personalizar.tamano"),
                Some(t!("personalizar.tamano_desc")),
            ))
            .child(div().flex().gap_1().children(botones))
            .into_any_element(),
    ));
    sec
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn mover_respeta_el_principal_y_lo_que_no_esta() {
        let ids = v(&["ps5", "ps4", "xbox:1", "captura"]);
        // El principal (ps5) no cuenta: ps4 no puede subir por encima de él.
        assert_eq!(mover(&ids, "ps5", &[], "ps4", -1), None);
        assert_eq!(
            mover(&ids, "ps5", &[], "xbox:1", -1),
            Some(v(&["xbox:1", "ps4", "captura"]))
        );
        assert_eq!(mover(&ids, "ps5", &[], "captura", 1), None);
        // Lo guardado que ahora no está se queda detrás.
        assert_eq!(
            mover(&ids, "ps5", &v(&["vieja", "ps4"]), "ps4", 1),
            Some(v(&["xbox:1", "ps4", "captura", "vieja"]))
        );
        assert_eq!(mover(&ids, "ps5", &[], "no-esta", 1), None);
    }

    #[test]
    fn por_uso_lo_reciente_primero() {
        let ids = v(&["a", "b", "c", "d"]);
        let r = |id: &str| crate::recientes::Reciente {
            id: id.to_owned(),
            nombre: id.to_owned(),
            clase: crate::recientes::Clase::Ps5,
            hora: 0,
        };
        assert_eq!(
            ordenar_por_uso(&ids, &[r("c"), r("a")]),
            v(&["c", "a", "b", "d"])
        );
        assert_eq!(ordenar_por_uso(&ids, &[]), ids);
    }
}

#[cfg(test)]
mod tests_openverse {
    use super::IDEAS;

    /// Extra: the quick searches have their label in every language (they're looked up at run
    /// time, so the key check of `t!` doesn't see them).
    #[test]
    fn las_ideas_estan_en_todos_los_idiomas() {
        for idioma in chiaki_i18n::idiomas() {
            for (clave, _) in IDEAS {
                assert!(idioma.tiene(clave), "{}: {clave}", idioma.id);
            }
        }
    }
}
