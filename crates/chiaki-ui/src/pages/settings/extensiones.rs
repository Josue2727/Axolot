//! Extra: Ajustes › Extensiones. Instalar desde un archivo (con el diálogo de capacidades),
//! abrir la carpeta y, por cada extensión instalada, su estado (y el de su código, si lleva), lo
//! que trae, sus ajustes, activarla o desactivarla y quitarla. El flujo está en
//! [`crate::extensiones`].

use std::cell::RefCell;

use chiaki_extensiones::manifiesto::{AjusteDeclarado, TipoAjuste};
use chiaki_extensiones::{marca, Estado, Instalada};
use chiaki_extensiones_codigo as codigo;
use chiaki_i18n::t;
use gpui::{
    div, img, prelude::FluentBuilder as _, px, AnyElement, App, Context, ElementId, FontWeight,
    Hsla, IntoElement, ObjectFit, ParentElement as _, SharedString, Styled, StyledImage as _,
    WeakEntity, Window,
};

use crate::app::AppShell;
use crate::components::{Button, ButtonVariant, Focos, Select, SelectOption, Slider, TextField, Toggle};
use crate::icons;
use crate::theme;

use super::{custom_row, info_row, Section};

thread_local! {
    /// Los focos de los controles de los ajustes de las extensiones (por orden en la página).
    static FOCOS: RefCell<Focos> = RefCell::new(Focos::default());
}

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

/// Cómo está su código (solo las que llevan y se cargaron en esta sesión).
fn estado_codigo(e: &Instalada, modo_seguro: bool) -> Option<(SharedString, Hsla, Option<String>)> {
    if e.codigo.is_none() || modo_seguro {
        return None;
    }
    Some(match codigo::estado(&e.id)? {
        codigo::Estado::Cargando => (t!("extensiones.codigo_cargando").into(), theme::text_secondary(), None),
        codigo::Estado::Corriendo => (t!("extensiones.codigo_corriendo").into(), theme::success(), None),
        codigo::Estado::NoCargada(m) => (
            t!("extensiones.codigo_no_cargada").into(),
            theme::danger(),
            Some(crate::extensiones::motivo_codigo(&m)),
        ),
        codigo::Estado::Detenida(m) => (
            t!("extensiones.codigo_detenida").into(),
            theme::warn(),
            Some(crate::extensiones::motivo_codigo(&m)),
        ),
    })
}

/// Abre o cierra la lista `id` (solo una abierta a la vez, como las demás de Ajustes).
fn abrir_lista(id: String) -> impl Fn(bool, &mut Window, &mut App) + 'static {
    move |abierta, _, cx| {
        super::mutate_state(cx, |s| {
            if abierta {
                s.open_select = Some(id.clone());
            } else if s.open_select.as_deref() == Some(id.as_str()) {
                s.open_select = None;
            }
        });
    }
}

/// El control de un ajuste, con su valor actual.
fn control(
    shell: WeakEntity<AppShell>,
    e: &Instalada,
    a: &AjusteDeclarado,
    valor: &str,
    foco: usize,
    cx: &mut Context<AppShell>,
) -> AnyElement {
    let id_ui = format!("extension-ajuste-{}-{}", e.id, a.clave);
    let (ext, clave) = (e.id.clone(), a.clave.clone());
    let cambiar = move |v: String, cx: &mut App| {
        let (ext, clave) = (ext.clone(), clave.clone());
        let _ = shell.update(cx, |shell, cx| {
            crate::extensiones::cambiar_ajuste(shell, &ext, &clave, &v, cx);
        });
    };
    let foco = FOCOS.with(|f| f.borrow_mut().de(foco, cx));
    match &a.tipo {
        TipoAjuste::Interruptor { .. } => Toggle::new(ElementId::Name(id_ui.into()), valor == "true")
            .focus_handle(foco)
            .on_change(move |v, _, cx| cambiar(v.to_string(), cx))
            .into_any_element(),
        TipoAjuste::Numero { min, max, paso, .. } => {
            let n = valor.parse::<i64>().unwrap_or(*min);
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    Slider::new(ElementId::Name(id_ui.into()), n as f64, *min as f64, *max as f64)
                        .step(*paso as f64)
                        .focus_handle(foco)
                        .on_change(move |v, _, cx| cambiar((v.round() as i64).to_string(), cx)),
                )
                .child(
                    div()
                        .min_w(px(40.0))
                        .text_size(px(theme::SIZE_CAPTION))
                        .text_color(theme::text_secondary())
                        .child(n.to_string()),
                )
                .into_any_element()
        }
        TipoAjuste::Lista { opciones, .. } => {
            let idioma = crate::extensiones::idioma();
            let opciones = opciones
                .iter()
                .map(|(id, nombre)| {
                    let nombre = e
                        .textos
                        .ajuste(&format!("{}.{id}", a.clave), idioma)
                        .unwrap_or(nombre);
                    SelectOption::new(id.clone(), nombre.to_owned())
                })
                .collect();
            Select::new(ElementId::Name(id_ui.clone().into()))
                .options(opciones)
                .selected(valor.to_owned())
                .open(super::is_open_cached(&id_ui))
                .focus_handle(foco)
                .on_open_change(abrir_lista(id_ui))
                .on_select(move |v, _, cx| cambiar(v.to_string(), cx))
                .into_any_element()
        }
        TipoAjuste::Texto { .. } => TextField::new(ElementId::Name(id_ui.into()))
            .value(valor.to_owned())
            .width(220.0)
            .focus_handle(foco)
            .on_change(move |v, _, cx| cambiar(v.to_string(), cx))
            .into_any_element(),
    }
}

/// Los ajustes que declara la extensión, cada uno con su control.
fn ajustes(e: &Instalada, focos: &mut usize, cx: &mut Context<AppShell>) -> Option<AnyElement> {
    let m = e.manifiesto.as_ref()?;
    if m.ajustes.is_empty() || !matches!(e.estado, Estado::Activa | Estado::Desactivada) {
        return None;
    }
    let idioma = crate::extensiones::idioma();
    let valores = crate::extensiones::valores_de(e);
    let shell = cx.entity().downgrade();
    let mut col = div()
        .mt(px(theme::SP_2))
        .pt(px(theme::SP_2))
        .border_t_1()
        .border_color(theme::hairline())
        .flex()
        .flex_col()
        .gap(px(theme::SP_3))
        .child(
            div()
                .text_size(px(theme::SIZE_CAPTION))
                .font_weight(FontWeight(600.0))
                .text_color(theme::text_secondary())
                .child(t!("extensiones.ajustes")),
        );
    for a in &m.ajustes {
        let nombre = e.textos.ajuste(&a.clave, idioma).unwrap_or(&a.nombre).to_owned();
        let descripcion = e
            .textos
            .ajuste(&format!("{}.descripcion", a.clave), idioma)
            .unwrap_or(&a.descripcion)
            .to_owned();
        let valor = valores.get(&a.clave).cloned().unwrap_or_else(|| a.defecto());
        let c = control(shell.clone(), e, a, &valor, *focos, cx);
        *focos += 1;
        col = col.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(theme::SP_4))
                .child(
                    super::label_col(&nombre, (!descripcion.is_empty()).then_some(descripcion.as_str()))
                        .flex_1(),
                )
                .child(div().flex_shrink_0().child(c)),
        );
    }
    Some(col.into_any_element())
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
    let mut focos = 0;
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
        let resumen = e.manifiesto.as_ref().map(|m| {
            if m.con_codigo() && e.cuantos_temas == 0 && e.cuantos_fondos == 0 {
                t!("extensiones.resumen_codigo", languages = e.textos.idiomas.len())
            } else {
                t!(
                    "extensiones.resumen",
                    themes = e.cuantos_temas,
                    backgrounds = e.cuantos_fondos,
                    languages = e.textos.idiomas.len()
                )
            }
        });
        let codigo = estado_codigo(e, cargadas.modo_seguro);
        let por_que_codigo = codigo.as_ref().and_then(|(_, c, p)| p.clone().map(|p| (p, *c)));
        let chip_codigo = codigo.map(|(t, c, _)| chip(t, c));
        let ajustes = ajustes(e, &mut focos, cx);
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
                                .child(chip(texto_estado, color))
                                .children(chip_codigo),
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
                        })
                        .when_some(por_que_codigo, |el, (p, c)| {
                            el.child(
                                div()
                                    .text_size(px(theme::SIZE_CAPTION))
                                    .text_color(c)
                                    .child(p),
                            )
                        })
                        .children(ajustes),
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
