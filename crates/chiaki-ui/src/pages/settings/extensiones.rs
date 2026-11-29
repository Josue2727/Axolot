//! Extra: Ajustes › Extensiones. Instalar desde un archivo (con el diálogo de capacidades),
//! abrir la carpeta y, por cada extensión instalada, su estado, lo que trae, activarla o
//! desactivarla y quitarla. El flujo está en [`crate::extensiones`].

use chiaki_extensiones::{marca, Estado, Instalada};
use chiaki_i18n::t;
use gpui::{
    div, img, prelude::FluentBuilder as _, px, AnyElement, Context, FontWeight, Hsla,
    IntoElement, ObjectFit, ParentElement as _, SharedString, Styled, StyledImage as _,
};

use crate::app::AppShell;
use crate::components::{Button, ButtonVariant, Toggle};
use crate::icons;
use crate::theme;

use super::{custom_row, info_row, Section};

/// Palabras para la búsqueda de Ajustes.
const ETIQUETAS: &str = "extensiones extensions extensión extension paquete package temas themes \
                         fondos backgrounds complementos addons plugins mods";

pub(super) fn sections(shell: &mut AppShell, cx: &mut Context<AppShell>) -> Vec<Section> {
    let cargadas = chiaki_extensiones::cargadas();
    vec![arriba(cargadas.modo_seguro, cx), instaladas(shell, &cargadas, cx)]
}

/// Qué son, el aviso del modo seguro y los botones de instalar y abrir la carpeta.
fn arriba(modo_seguro: bool, cx: &mut Context<AppShell>) -> Section {
    let mut sec = Section::new(t!("extensiones.titulo"));
    if modo_seguro {
        sec.push(custom_row(
            t!("extensiones.modo_seguro_titulo"),
            None,
            ETIQUETAS,
            true,
            aviso(
                t!("extensiones.modo_seguro_titulo"),
                t!("extensiones.modo_seguro", flag = marca::OPCIONES_MODO_SEGURO[1]),
                theme::warn(),
            ),
        ));
    }
    sec.push(custom_row(
        t!("extensiones.desc"),
        None,
        ETIQUETAS,
        true,
        div()
            .flex()
            .flex_col()
            .gap(px(theme::SP_3))
            .child(
                div()
                    .text_size(px(theme::SIZE_BODY))
                    .text_color(theme::text_secondary())
                    .child(t!("extensiones.desc")),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(theme::SP_2))
                    .child(
                        Button::new("extensiones-instalar", t!("extensiones.instalar"))
                            .variant(ButtonVariant::Primary)
                            .icono(icons::paths::PLUS)
                            .on_click(cx.listener(|shell, _, _, cx| {
                                crate::extensiones::elegir_paquete(shell, cx);
                            })),
                    )
                    .child(
                        Button::new("extensiones-carpeta", t!("extensiones.abrir_carpeta"))
                            .variant(ButtonVariant::Ghost)
                            .icono(icons::paths::FOLDER)
                            .on_click(cx.listener(|shell, _, _, cx| {
                                crate::extensiones::abrir_carpeta(shell, cx);
                            })),
                    ),
            )
            .child(
                div()
                    .text_size(px(theme::SIZE_CAPTION))
                    .text_color(theme::text_secondary())
                    .child(t!("extensiones.formatos", ext = marca::EXTENSION_ARCHIVO)),
            )
            .into_any_element(),
    ));
    sec
}

fn aviso(titulo: &str, texto: String, color: Hsla) -> AnyElement {
    div()
        .flex()
        .gap_2()
        .p(px(theme::SP_3))
        .rounded(px(theme::RADIUS_MD))
        .bg(color.opacity(0.12))
        .border_1()
        .border_color(color.opacity(0.45))
        .child(icons::icon(icons::paths::INFO, 16.0, color))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_size(px(theme::SIZE_BODY))
                        .font_weight(FontWeight(600.0))
                        .text_color(theme::text_primary())
                        .child(titulo.to_owned()),
                )
                .child(
                    div()
                        .text_size(px(theme::SIZE_CAPTION))
                        .text_color(theme::text_secondary())
                        .child(texto),
                ),
        )
        .into_any_element()
}

/// El estado, con su color y, si no se puede usar, por qué.
fn estado(e: &Instalada, modo_seguro: bool) -> (SharedString, Hsla, Option<String>) {
    match &e.estado {
        Estado::Activa if modo_seguro => {
            (t!("extensiones.no_cargada").into(), theme::warn(), None)
        }
        Estado::Activa => (t!("extensiones.activa").into(), theme::success(), None),
        Estado::Desactivada => (t!("extensiones.desactivada").into(), theme::text_secondary(), None),
        Estado::Incompatible(i) => (
            t!("extensiones.incompatible").into(),
            theme::warn(),
            Some(crate::extensiones::incompatible(i)),
        ),
        Estado::Danada(p) => (
            t!("extensiones.danada").into(),
            theme::danger(),
            Some(crate::extensiones::motivo(p)),
        ),
    }
}

fn chip(texto: SharedString, color: Hsla) -> AnyElement {
    div()
        .px(px(8.0))
        .py(px(2.0))
        .rounded(px(theme::RADIUS_SM))
        .bg(color.opacity(0.16))
        .text_size(px(theme::SIZE_CAPTION))
        .font_weight(FontWeight(600.0))
        .text_color(color)
        .child(texto)
        .into_any_element()
}

fn instaladas(
    _shell: &mut AppShell,
    cargadas: &chiaki_extensiones::Cargadas,
    cx: &mut Context<AppShell>,
) -> Section {
    let mut sec = Section::new(t!("extensiones.instaladas"));
    if cargadas.extensiones.is_empty() {
        sec.push(info_row(
            &t!("extensiones.ninguna", ext = marca::EXTENSION_ARCHIVO),
            ETIQUETAS,
        ));
        return sec;
    }
    let idioma = crate::extensiones::idioma();
    for (i, e) in cargadas.extensiones.iter().enumerate() {
        let nombre = e.nombre(idioma).to_owned();
        let descripcion = e.descripcion(idioma).to_owned();
        let datos = e.manifiesto.as_ref().map(|m| {
            t!(
                "extensiones.datos",
                version = m.version,
                author = m.autor,
                license = m.licencia
            )
        });
        let (texto_estado, color, por_que) = estado(e, cargadas.modo_seguro);
        // Se puede encender o apagar si es válida (activa o apagada) y no estamos en modo seguro.
        let se_puede = !cargadas.modo_seguro
            && matches!(e.estado, Estado::Activa | Estado::Desactivada);
        let encendida = matches!(e.estado, Estado::Activa);
        let resumen = e.manifiesto.as_ref().map(|_| {
            t!(
                "extensiones.resumen",
                themes = e.cuantos_temas,
                backgrounds = e.cuantos_fondos,
                languages = e.textos.idiomas.len()
            )
        });
        let icono: AnyElement = match &e.icono {
            Some(ruta) => img(ruta.clone())
                .size(px(40.0))
                .rounded(px(theme::RADIUS_SM))
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            None => div()
                .size(px(40.0))
                .flex_shrink_0()
                .rounded(px(theme::RADIUS_SM))
                .bg(theme::surface2())
                .flex()
                .items_center()
                .justify_center()
                .child(icons::icon(icons::paths::LAYERS, 20.0, theme::accent_soft()))
                .into_any_element(),
        };
        let id_toggle = e.id.clone();
        let shell_toggle = cx.entity().downgrade();
        let id_quitar = e.id.clone();
        let nombre_quitar = nombre.clone();
        let busqueda = format!("{nombre} {descripcion} {}", e.id);
        sec.push(custom_row(
            &busqueda,
            None,
            ETIQUETAS,
            true,
            div()
                .flex()
                .items_start()
                .gap(px(theme::SP_3))
                .child(icono)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .text_size(px(theme::SIZE_BODY))
                                        .font_weight(FontWeight(600.0))
                                        .text_color(theme::text_primary())
                                        .child(nombre.clone()),
                                )
                                .child(chip(texto_estado, color)),
                        )
                        .when_some(datos, |el, d| {
                            el.child(
                                div()
                                    .text_size(px(theme::SIZE_CAPTION))
                                    .text_color(theme::text_secondary())
                                    .child(d),
                            )
                        })
                        .when(!descripcion.is_empty(), |el| {
                            el.child(
                                div()
                                    .text_size(px(theme::SIZE_BODY))
                                    .text_color(theme::text_secondary())
                                    .child(descripcion.clone()),
                            )
                        })
                        .when_some(resumen, |el, r| {
                            el.child(
                                div()
                                    .text_size(px(theme::SIZE_CAPTION))
                                    .text_color(theme::text_secondary())
                                    .child(r),
                            )
                        })
                        .when_some(por_que, |el, p| {
                            el.child(
                                div()
                                    .text_size(px(theme::SIZE_CAPTION))
                                    .text_color(color)
                                    .child(p),
                            )
                        }),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap(px(theme::SP_2))
                        .when(se_puede, |el| {
                            el.child(Toggle::new(("extension-activa", i), encendida).on_change(
                                move |activa, _, cx| {
                                    let _ = shell_toggle.update(cx, |shell, cx| {
                                        crate::extensiones::activar(shell, &id_toggle, activa, cx);
                                    });
                                },
                            ))
                        })
                        .child(
                            Button::new(("extension-quitar", i), t!("extensiones.quitar"))
                                .variant(ButtonVariant::Ghost)
                                .icono(icons::paths::TRASH)
                                .on_click(cx.listener(move |shell, _, _, cx| {
                                    crate::extensiones::confirmar_quitar(
                                        shell,
                                        id_quitar.clone(),
                                        nombre_quitar.clone(),
                                        cx,
                                    );
                                })),
                        ),
                )
                .into_any_element(),
        ));
    }
    sec
}
