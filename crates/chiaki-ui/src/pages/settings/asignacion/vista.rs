//! Cómo se ve «Configurar controles…». Todo color sale del tema.

use std::time::Instant;

use chiaki_core::controller::ControllerState;
use chiaki_i18n::t;
use chiaki_input::asignacion::{self as a, Fuente, Grupo, MapaTeclado, NombreInvalido, Palanca};
use chiaki_input::GamepadDeviceInfo;
use gpui::{
    div, prelude::FluentBuilder as _, px, AnyElement, App, ClickEvent, ElementId, FontWeight,
    InteractiveElement as _, IntoElement as _, MouseButton, MouseDownEvent, ParentElement as _,
    ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::dibujo::{self, Datos, Modelo, Rotulo, Toque};
use super::estado::{Entrada, Foco, Mapa, Pantalla, Sel};
use crate::components::SectionLabel;
use crate::{icons, theme};

/// Ancho del dibujo.
const ANCHO_DIBUJO: f32 = 456.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tipo {
    Normal,
    Principal,
    Peligro,
}

/// Un botón que se elige con el foco de la pantalla (Tab, flechas, cruceta) o con el mouse.
fn boton(
    id: impl Into<SharedString>,
    texto: impl Into<SharedString>,
    este: Foco,
    foco: Foco,
    tipo: Tipo,
    desactivado: bool,
) -> AnyElement {
    let enfocado = este == foco;
    let (fondo, tinta) = match (tipo, desactivado) {
        (_, true) => (theme::surface2(), theme::text_disabled()),
        (Tipo::Principal, _) => (theme::accent(), theme::accent_text()),
        (Tipo::Peligro, _) => (theme::danger(), theme::bg()),
        (Tipo::Normal, _) => (theme::surface(), theme::text_primary()),
    };
    div()
        .id(ElementId::Name(id.into()))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .whitespace_nowrap()
        .px(px(theme::SP_3))
        .py(px(theme::SP_1 + 2.0))
        .rounded(px(theme::RADIUS_MD))
        .text_size(px(theme::SIZE_BODY))
        .bg(fondo)
        .text_color(tinta)
        .border(px(if enfocado { 2.0 } else { 1.0 }))
        .border_color(if enfocado {
            theme::accent_soft()
        } else {
            theme::hairline()
        })
        .when(!desactivado, |el| {
            el.cursor_pointer()
                .hover(|s| s.border_color(theme::accent_soft()))
                .on_click(move |_: &ClickEvent, w: &mut Window, cx: &mut App| {
                    super::elegir(este, w, cx)
                })
        })
        .when(desactivado, |el| {
            el.on_click(|_: &ClickEvent, _w: &mut Window, cx: &mut App| cx.stop_propagation())
        })
        .child(texto.into())
        .into_any_element()
}

fn texto(s: impl Into<SharedString>, tam: f32, color: gpui::Hsla) -> gpui::Div {
    div().text_size(px(tam)).text_color(color).child(s.into())
}

fn rotulo(r: Rotulo, color: gpui::Hsla) -> AnyElement {
    match r {
        Rotulo::Glifo(ruta) => gpui::svg()
            .path(ruta)
            .size(px(14.0))
            .flex_none()
            .text_color(color)
            .into_any_element(),
        Rotulo::Texto(s) => texto(s, theme::SIZE_BODY, color)
            .whitespace_nowrap()
            .into_any_element(),
    }
}

/// El modelo que se dibuja para el dispositivo elegido.
fn modelo(p: &Pantalla) -> Modelo {
    match (&p.sel, &p.info) {
        (Sel::Mando(_), Some(info)) => dibujo::modelo(info),
        _ => Modelo::TECLADO,
    }
}

/// El lugar del dibujo que corresponde a un destino.
fn toque_de(d: u32) -> Toque {
    match a::direccion(d) {
        Some((eje, _)) => Toque::Palanca(eje.palanca()),
        None => Toque::Destino(d),
    }
}

fn nombre_grupo(g: Grupo) -> &'static str {
    match g {
        Grupo::Botones => t!("asignacion.grupo.botones"),
        Grupo::Cruceta => t!("asignacion.grupo.cruceta"),
        Grupo::Palancas => t!("asignacion.grupo.palancas"),
        Grupo::Gatillos => t!("asignacion.grupo.gatillos"),
        Grupo::Sistema => t!("asignacion.grupo.sistema"),
    }
}

/// Posición de la fila de `d` entre los hijos de la lista (títulos de grupo incluidos).
pub(crate) fn indice_fila(d: u32) -> Option<usize> {
    let mut i = 0;
    for g in Grupo::TODOS {
        i += 1; // el título
        for dest in a::DESTINOS.iter().filter(|x| a::grupo(**x) == Some(g)) {
            if *dest == d {
                return Some(i);
            }
            i += 1;
        }
    }
    None
}

/// Lo que recibiría la consola ahora.
fn salida(p: &Pantalla) -> ControllerState {
    match &p.mapa {
        Mapa::Teclado(m) => m.mapper().apply_keyboard_state(&p.teclas),
        Mapa::Mando { mapa, .. } => mapa.aplicar(&p.crudo, p.zona_general),
    }
}

/// Lo que da `d` de fábrica en este dispositivo.
fn de_fabrica(p: &Pantalla, fabrica_teclado: &MapaTeclado, d: u32) -> Option<Entrada> {
    match p.mapa {
        Mapa::Teclado(_) => fabrica_teclado.entrada(d).map(Entrada::Tecla),
        Mapa::Mando { .. } => Fuente::por_defecto(d).map(Entrada::Fuente),
    }
}

enum Chip {
    Texto(SharedString),
    Rotulo(Rotulo),
}

fn chip_entrada(p: &Pantalla, por_posicion: bool, e: Entrada) -> Chip {
    match e {
        Entrada::Tecla(k) => Chip::Texto(k.to_qt_name().into()),
        Entrada::Fuente(f) => Chip::Rotulo(dibujo::nombre_fuente(modelo(p), por_posicion, f)),
    }
}

fn nombre_entrada(p: &Pantalla, por_posicion: bool, e: Entrada) -> SharedString {
    match chip_entrada(p, por_posicion, e) {
        Chip::Texto(s) => s,
        Chip::Rotulo(Rotulo::Texto(s)) => s.into(),
        Chip::Rotulo(Rotulo::Glifo(g)) => match g {
            dibujo::glifos::CRUZ => super::nombre_destino(chiaki_core::controller::BUTTON_CROSS),
            dibujo::glifos::CIRCULO => super::nombre_destino(chiaki_core::controller::BUTTON_MOON),
            dibujo::glifos::CUADRADO => super::nombre_destino(chiaki_core::controller::BUTTON_BOX),
            _ => super::nombre_destino(chiaki_core::controller::BUTTON_PYRAMID),
        }
        .into(),
    }
}

/// La pantalla entera.
pub(crate) fn pantalla(
    p: &Pantalla,
    lista: &[(Sel, Option<GamepadDeviceInfo>)],
    por_posicion: bool,
    desplazar: &ScrollHandle,
    ahora: Instant,
) -> AnyElement {
    let salida = salida(p);
    let mut raiz = div()
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(theme::SP_3))
        .p(px(theme::SP_5))
        .bg(theme::bg())
        .text_color(theme::text_primary())
        .child(cabecera(p))
        .child(selector(p, lista))
        .child(perfiles(p))
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(theme::SP_5))
                .flex_1()
                .min_h_0()
                .child(izquierda(p, por_posicion, &salida))
                .child(derecha(p, por_posicion, &salida, desplazar, ahora)),
        )
        .child(pie(p));
    if let Some(c) = &p.captura {
        raiz = raiz.child(aviso_captura(p, c, por_posicion, ahora));
    }
    if p.pregunta() {
        raiz = raiz.child(pregunta(p, por_posicion));
    }
    raiz.into_any_element()
}

fn cabecera(p: &Pantalla) -> AnyElement {
    div()
        .flex()
        .items_start()
        .justify_between()
        .gap(px(theme::SP_4))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(theme::SIZE_TITLE))
                        .font_weight(FontWeight(theme::WEIGHT_TITLE))
                        .child(t!("asignacion.titulo")),
                )
                .child(texto(
                    t!("asignacion.subtitulo"),
                    theme::SIZE_CAPTION,
                    theme::text_secondary(),
                )),
        )
        .child(boton(
            "asig-cerrar",
            t!("asignacion.cerrar"),
            Foco::Cerrar,
            p.foco,
            Tipo::Normal,
            false,
        ))
        .into_any_element()
}

fn etiqueta(s: &'static str) -> gpui::Div {
    div()
        .w(px(96.0))
        .flex_none()
        .text_size(px(theme::SIZE_CAPTION))
        .text_color(theme::text_secondary())
        .child(s)
}

fn chip_elegible(
    id: String,
    titulo: SharedString,
    detalle: Option<&'static str>,
    este: Foco,
    p: &Pantalla,
    elegido: bool,
) -> AnyElement {
    let enfocado = p.foco == este;
    div()
        .id(ElementId::Name(id.into()))
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .px(px(theme::SP_3))
        .py(px(theme::SP_1 + 2.0))
        .rounded(px(theme::RADIUS_MD))
        .cursor_pointer()
        .bg(if elegido {
            theme::accent().opacity(0.18)
        } else {
            theme::surface()
        })
        .border(px(if enfocado { 2.0 } else { 1.0 }))
        .border_color(if enfocado {
            theme::accent_soft()
        } else if elegido {
            theme::accent()
        } else {
            theme::hairline()
        })
        .hover(|s| s.border_color(theme::accent_soft()))
        .on_click(move |_: &ClickEvent, w: &mut Window, cx: &mut App| super::elegir(este, w, cx))
        .child(
            div()
                .text_size(px(theme::SIZE_BODY))
                .whitespace_nowrap()
                .text_color(theme::text_primary())
                .child(titulo),
        )
        .when_some(detalle, |el, d| {
            el.child(texto(d, theme::SIZE_CAPTION, theme::text_secondary()).whitespace_nowrap())
        })
        .into_any_element()
}

fn selector(p: &Pantalla, lista: &[(Sel, Option<GamepadDeviceInfo>)]) -> AnyElement {
    let mut fila = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(theme::SP_2))
        .child(etiqueta(t!("asignacion.dispositivo")));
    let mandos = lista
        .iter()
        .filter(|(s, _)| matches!(s, Sel::Mando(_)))
        .count();
    let mut n_mando = 0;
    for (i, (sel, info)) in lista.iter().enumerate() {
        let (titulo, detalle): (SharedString, Option<&'static str>) = match (sel, info) {
            (Sel::Mando(_), Some(info)) => {
                n_mando += 1;
                let mut nombre = if info.name.trim().is_empty() {
                    t!("asignacion.mando_sin_nombre").to_owned()
                } else {
                    info.name.trim().to_owned()
                };
                if mandos > 1 {
                    nombre = format!("{nombre} ({n_mando})");
                }
                (nombre.into(), Some(dibujo::modelo(info).tipo()))
            }
            _ => (t!("asignacion.teclado").into(), None),
        };
        fila = fila.child(chip_elegible(
            format!("asig-disp-{i}"),
            titulo,
            detalle,
            Foco::Dispositivo(i),
            p,
            *sel == p.sel,
        ));
    }
    if mandos == 0 {
        fila = fila.child(texto(
            t!("asignacion.sin_mandos"),
            theme::SIZE_CAPTION,
            theme::text_secondary(),
        ));
    }
    fila.into_any_element()
}

fn perfiles(p: &Pantalla) -> AnyElement {
    let mut fila = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(theme::SP_2))
        .child(etiqueta(t!("asignacion.perfil.titulo")))
        .child(chip_elegible(
            "asig-perfil-0".into(),
            t!("asignacion.perfil.ninguno").into(),
            None,
            Foco::Perfil(0),
            p,
            p.perfil.is_none(),
        ));
    for (i, perfil) in p.perfiles_del_tipo().iter().enumerate() {
        fila = fila.child(chip_elegible(
            format!("asig-perfil-{}", i + 1),
            perfil.nombre.clone().into(),
            None,
            Foco::Perfil(i + 1),
            p,
            p.perfil.as_deref() == Some(perfil.nombre.as_str()),
        ));
    }
    let hay = p.perfil.is_some();
    let modificado = p.perfil_modificado();
    fila = fila
        .child(div().w(px(theme::SP_3)))
        .child(boton(
            "asig-nuevo",
            t!("asignacion.perfil.nuevo"),
            Foco::Nuevo,
            p.foco,
            Tipo::Normal,
            false,
        ))
        .child(boton(
            "asig-guardar",
            t!("asignacion.perfil.guardar"),
            Foco::Guardar,
            p.foco,
            if modificado {
                Tipo::Principal
            } else {
                Tipo::Normal
            },
            hay && !modificado,
        ))
        .child(boton(
            "asig-borrar",
            t!("asignacion.perfil.borrar"),
            Foco::Borrar,
            p.foco,
            Tipo::Normal,
            !hay,
        ))
        .child(boton(
            "asig-restablecer",
            t!("asignacion.perfil.restablecer"),
            Foco::Restablecer,
            p.foco,
            Tipo::Normal,
            p.mapa.es_de_fabrica(),
        ));
    if modificado {
        fila = fila.child(texto(
            t!("asignacion.perfil.modificado"),
            theme::SIZE_CAPTION,
            theme::warn(),
        ));
    }
    fila.into_any_element()
}

fn izquierda(p: &Pantalla, por_posicion: bool, salida: &ControllerState) -> AnyElement {
    let m = modelo(p);
    let fabrica = MapaTeclado::de_fabrica();
    let mut cambiados = Vec::new();
    let mut vacios = Vec::new();
    for d in a::DESTINOS {
        match p.mapa.entrada(d) {
            None => vacios.push(d),
            Some(e) if Some(e) != de_fabrica(p, &fabrica, d) => cambiados.push(d),
            Some(_) => {}
        }
    }
    let zonas = p.mapa.mando().map_or([0, 0], |mm| {
        [Palanca::Izq, Palanca::Der].map(|pal| mm.zona(pal, p.zona_general))
    });
    let elegido = match p.foco {
        Foco::Fila(d) | Foco::Quitar(d) => Some(toque_de(d)),
        _ => None,
    };
    let capturando = p.captura.as_ref().map(|c| match c.palanca {
        Some(pal) => Toque::Palanca(pal),
        None => toque_de(c.destino),
    });
    let crudo = if p.es_teclado() { salida } else { &p.crudo };
    let datos = Datos {
        modelo: m,
        por_posicion,
        teclado: p.es_teclado(),
        crudo,
        salida,
        zonas,
        cambiados: &cambiados,
        vacios: &vacios,
        elegido,
        capturando,
    };
    let mut col = div()
        .id("asig-izquierda")
        .flex()
        .flex_col()
        .flex_none()
        .w(px(ANCHO_DIBUJO + 2.0 * theme::SP_3))
        .gap(px(theme::SP_3))
        .min_h_0()
        .overflow_y_scroll()
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(theme::SP_2))
                .p(px(theme::SP_3))
                .rounded(px(theme::RADIUS_LG))
                .bg(theme::surface())
                .border_1()
                .border_color(theme::hairline())
                .child(dibujo::dibujo(&datos, ANCHO_DIBUJO))
                .child(texto(
                    if p.es_teclado() {
                        t!("asignacion.vivo.teclado")
                    } else {
                        t!("asignacion.vivo.leyenda")
                    },
                    theme::SIZE_CAPTION,
                    theme::text_secondary(),
                )),
        );
    if let Some(mm) = p.mapa.mando() {
        col = col.child(palancas(p, mm));
    }
    col.into_any_element()
}

fn paso(id: String, signo: &'static str, foco: Foco, subir: bool) -> AnyElement {
    div()
        .id(ElementId::Name(id.into()))
        .size(px(26.0))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(theme::RADIUS_SM))
        .bg(theme::surface2())
        .border_1()
        .border_color(theme::hairline())
        .cursor_pointer()
        .hover(|s| s.border_color(theme::accent_soft()))
        .text_color(theme::text_primary())
        .on_click(move |_: &ClickEvent, w: &mut Window, cx: &mut App| {
            super::ajustar(foco, subir, w, cx)
        })
        .child(signo)
        .into_any_element()
}

fn ajuste(id: &str, titulo: &'static str, valor: String, foco: Foco, p: &Pantalla) -> AnyElement {
    let enfocado = p.foco == foco;
    div()
        .id(ElementId::Name(format!("asig-{id}").into()))
        .flex()
        .items_center()
        .gap(px(theme::SP_2))
        .px(px(theme::SP_2))
        .py(px(theme::SP_1))
        .rounded(px(theme::RADIUS_SM))
        .border(px(if enfocado { 2.0 } else { 1.0 }))
        .border_color(if enfocado {
            theme::accent_soft()
        } else {
            gpui::transparent_black()
        })
        .on_click(move |_: &ClickEvent, w: &mut Window, cx: &mut App| super::elegir(foco, w, cx))
        .child(texto(titulo, theme::SIZE_BODY, theme::text_primary()).flex_1())
        .child(paso(format!("asig-{id}-menos"), "−", foco, false))
        .child(
            texto(valor, theme::SIZE_BODY, theme::text_primary())
                .min_w(px(92.0))
                .flex()
                .justify_center()
                .whitespace_nowrap(),
        )
        .child(paso(format!("asig-{id}-mas"), "+", foco, true))
        .into_any_element()
}

fn palancas(p: &Pantalla, mm: &a::MapaMando) -> AnyElement {
    let mut caja = div()
        .flex()
        .flex_col()
        .gap(px(theme::SP_2))
        .p(px(theme::SP_3))
        .rounded(px(theme::RADIUS_LG))
        .bg(theme::surface())
        .border_1()
        .border_color(theme::hairline())
        .child(SectionLabel::new(t!("asignacion.palancas.titulo")));
    for (pal, nombre, id) in [
        (Palanca::Izq, t!("asignacion.palancas.izquierda"), "izq"),
        (Palanca::Der, t!("asignacion.palancas.derecha"), "der"),
    ] {
        let i = pal.indice();
        let zona = match mm.zona_muerta[i] {
            Some(z) => t!("asignacion.palancas.porcentaje", n = z),
            None => t!("asignacion.palancas.zona_general", n = p.zona_general),
        };
        let rango = t!("asignacion.palancas.porcentaje", n = mm.rango[i]);
        caja = caja
            .child(
                div()
                    .mt(px(theme::SP_1))
                    .text_size(px(theme::SIZE_BODY))
                    .font_weight(FontWeight(theme::WEIGHT_HEADLINE))
                    .child(nombre),
            )
            .child(ajuste(
                &format!("zona-{id}"),
                t!("asignacion.palancas.zona"),
                zona,
                Foco::Zona(pal),
                p,
            ))
            .child(ajuste(
                &format!("rango-{id}"),
                t!("asignacion.palancas.recorrido"),
                rango,
                Foco::Rango(pal),
                p,
            ))
            .child(div().flex().child(boton(
                format!("asig-invertir-{id}"),
                t!("asignacion.palancas.invertir"),
                Foco::Invertir(pal),
                p.foco,
                Tipo::Normal,
                false,
            )));
    }
    caja.child(texto(
        t!("asignacion.palancas.ayuda"),
        theme::SIZE_CAPTION,
        theme::text_secondary(),
    ))
    .child(div().flex().pt(px(theme::SP_1)).child(boton(
        "asig-vibrar",
        if p.vibrar_hasta.is_some() {
            t!("asignacion.vibrando")
        } else {
            t!("asignacion.vibrar")
        },
        Foco::Vibrar,
        p.foco,
        Tipo::Normal,
        false,
    )))
    .into_any_element()
}

fn derecha(
    p: &Pantalla,
    por_posicion: bool,
    salida: &ControllerState,
    desplazar: &ScrollHandle,
    ahora: Instant,
) -> AnyElement {
    let mut lista = div()
        .id("asig-lista")
        .flex()
        .flex_col()
        .gap(px(2.0))
        .flex_1()
        .min_w_0()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(desplazar);
    for g in Grupo::TODOS {
        lista = lista.child(
            div()
                .pt(px(theme::SP_2))
                .child(SectionLabel::new(nombre_grupo(g))),
        );
        for d in a::DESTINOS
            .iter()
            .copied()
            .filter(|d| a::grupo(*d) == Some(g))
        {
            lista = lista.child(fila(p, d, por_posicion, salida, ahora));
        }
    }
    lista.into_any_element()
}

fn fila(
    p: &Pantalla,
    d: u32,
    por_posicion: bool,
    salida: &ControllerState,
    ahora: Instant,
) -> AnyElement {
    let enfocada = p.foco == Foco::Fila(d);
    let quitar_enfocado = p.foco == Foco::Quitar(d);
    let capturando = p
        .captura
        .as_ref()
        .filter(|c| c.destino == d || c.palanca.is_some_and(|pal| pal.direcciones().contains(&d)));
    let activo = Fuente::por_defecto(d).is_some_and(|f| f.valor(salida) >= a::UMBRAL_DIGITAL);
    let entrada = p.mapa.entrada(d);
    let simbolo = match d {
        chiaki_core::controller::BUTTON_CROSS => Some(dibujo::glifos::CRUZ),
        chiaki_core::controller::BUTTON_MOON => Some(dibujo::glifos::CIRCULO),
        chiaki_core::controller::BUTTON_BOX => Some(dibujo::glifos::CUADRADO),
        chiaki_core::controller::BUTTON_PYRAMID => Some(dibujo::glifos::TRIANGULO),
        _ => None,
    };
    let valor: AnyElement = match (capturando, entrada) {
        (Some(c), _) => texto(
            format!(
                "{} {}",
                t!("asignacion.esperando"),
                t!("asignacion.captura.cuenta", n = c.segundos(ahora))
            ),
            theme::SIZE_BODY,
            theme::warn(),
        )
        .whitespace_nowrap()
        .into_any_element(),
        (None, None) => texto(
            t!("asignacion.sin_asignar"),
            theme::SIZE_BODY,
            theme::text_disabled(),
        )
        .whitespace_nowrap()
        .into_any_element(),
        (None, Some(e)) => {
            let cont = match chip_entrada(p, por_posicion, e) {
                Chip::Texto(s) => texto(s, theme::SIZE_BODY, theme::text_primary())
                    .whitespace_nowrap()
                    .into_any_element(),
                Chip::Rotulo(r) => rotulo(r, theme::text_primary()),
            };
            div()
                .flex()
                .items_center()
                .px(px(theme::SP_2))
                .py(px(2.0))
                .rounded(px(theme::RADIUS_SM))
                .bg(theme::surface2())
                .border_1()
                .border_color(theme::hairline())
                .child(cont)
                .into_any_element()
        }
    };
    div()
        .id(ElementId::Name(format!("asig-fila-{d:x}").into()))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(theme::SP_2))
        .px(px(theme::SP_2))
        .py(px(theme::SP_1 + 1.0))
        .rounded(px(theme::RADIUS_SM))
        .cursor_pointer()
        .bg(if capturando.is_some() {
            theme::warn().opacity(0.12)
        } else if enfocada {
            theme::accent().opacity(0.10)
        } else {
            gpui::transparent_black()
        })
        .border(px(if enfocada { 2.0 } else { 1.0 }))
        .border_color(if enfocada {
            theme::accent_soft()
        } else {
            gpui::transparent_black()
        })
        .hover(|s| s.bg(theme::surface()))
        .on_click(move |_: &ClickEvent, w: &mut Window, cx: &mut App| {
            super::elegir(Foco::Fila(d), w, cx)
        })
        .on_mouse_down(
            MouseButton::Right,
            move |_: &MouseDownEvent, w: &mut Window, cx: &mut App| super::quitar_destino(d, w, cx),
        )
        // Se enciende cuando la consola recibiría este destino.
        .child(
            div()
                .size(px(8.0))
                .flex_none()
                .rounded_full()
                .bg(if activo {
                    theme::accent()
                } else {
                    theme::surface2()
                }),
        )
        .when_some(simbolo, |el, g| {
            el.child(rotulo(Rotulo::Glifo(g), theme::text_secondary()))
        })
        .child(
            texto(
                super::nombre_destino(d),
                theme::SIZE_BODY,
                theme::text_primary(),
            )
            .flex_1()
            .min_w_0(),
        )
        .child(valor)
        .child(
            div()
                .id(ElementId::Name(format!("asig-quitar-{d:x}").into()))
                .size(px(26.0))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(theme::RADIUS_SM))
                .border(px(if quitar_enfocado { 2.0 } else { 1.0 }))
                .border_color(if quitar_enfocado {
                    theme::accent_soft()
                } else {
                    gpui::transparent_black()
                })
                .hover(|s| s.bg(theme::surface2()))
                .on_click(move |_: &ClickEvent, w: &mut Window, cx: &mut App| {
                    super::quitar_destino(d, w, cx)
                })
                .child(icons::icon(
                    icons::paths::CLOSE,
                    14.0,
                    if entrada.is_some() {
                        theme::text_secondary()
                    } else {
                        theme::text_disabled()
                    },
                )),
        )
        .into_any_element()
}

fn pie(p: &Pantalla) -> AnyElement {
    let mut fila = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(theme::SP_4))
        .child(texto(
            t!("asignacion.ayuda.teclado"),
            theme::SIZE_CAPTION,
            theme::text_secondary(),
        ))
        .child(texto(
            t!("asignacion.ayuda.mando"),
            theme::SIZE_CAPTION,
            theme::text_secondary(),
        ))
        .child(texto(
            t!("asignacion.ayuda.raton"),
            theme::SIZE_CAPTION,
            theme::text_secondary(),
        ));
    if let Some(av) = &p.aviso {
        fila = fila.child(
            div()
                .px(px(theme::SP_2))
                .py(px(2.0))
                .rounded(px(theme::RADIUS_SM))
                .bg(if av.malo {
                    theme::warn().opacity(0.16)
                } else {
                    theme::success().opacity(0.16)
                })
                .text_size(px(theme::SIZE_CAPTION))
                .text_color(if av.malo {
                    theme::warn()
                } else {
                    theme::success()
                })
                .child(av.texto.clone()),
        );
    }
    fila.into_any_element()
}

fn tarjeta() -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(theme::SP_2))
        .p(px(theme::SP_4))
        .rounded(px(theme::RADIUS_LG))
        .bg(theme::surface2())
        .border_1()
        .border_color(theme::outline())
}

/// La captura en curso: arriba, sin tapar el dibujo (se ve lo que se aprieta).
fn aviso_captura(
    p: &Pantalla,
    c: &super::estado::EnCaptura,
    por_posicion: bool,
    ahora: Instant,
) -> AnyElement {
    let nombre = match c.palanca {
        Some(Palanca::Izq) => t!("asignacion.palancas.izquierda"),
        Some(Palanca::Der) => t!("asignacion.palancas.derecha"),
        None => super::nombre_destino(c.destino),
    };
    let pedido = if p.es_teclado() {
        t!("asignacion.captura.teclado")
    } else if c.palanca.is_some() {
        t!("asignacion.captura.palanca")
    } else {
        t!("asignacion.captura.mando")
    };
    let pendiente = c.mando.as_ref().and_then(|m| m.pendiente());
    let resto = c.resto(ahora);
    div()
        .absolute()
        .top(px(theme::SP_5))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            tarjeta()
                .id("asig-captura")
                .w(px(460.0))
                .border_color(theme::warn())
                .on_click(|_: &ClickEvent, _w: &mut Window, cx: &mut App| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(theme::SP_3))
                        .child(
                            div()
                                .text_size(px(theme::SIZE_HEADLINE))
                                .font_weight(FontWeight(theme::WEIGHT_HEADLINE))
                                .child(t!("asignacion.captura.titulo", destino = nombre)),
                        )
                        .child(texto(
                            t!("asignacion.captura.cuenta", n = c.segundos(ahora)),
                            theme::SIZE_HEADLINE,
                            theme::warn(),
                        )),
                )
                .child(texto(pedido, theme::SIZE_BODY, theme::text_secondary()))
                .when_some(pendiente, |el, f| {
                    el.child(texto(
                        t!(
                            "asignacion.captura.soltar",
                            entrada = nombre_entrada(p, por_posicion, Entrada::Fuente(f))
                        ),
                        theme::SIZE_BODY,
                        theme::accent_soft(),
                    ))
                })
                .child(
                    div()
                        .h(px(6.0))
                        .w_full()
                        .rounded_full()
                        .bg(theme::surface())
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative(resto))
                                .rounded_full()
                                .bg(theme::warn()),
                        ),
                )
                .child(texto(
                    if p.es_teclado() {
                        t!("asignacion.captura.cancelar_teclado")
                    } else {
                        t!("asignacion.captura.cancelar_mando")
                    },
                    theme::SIZE_CAPTION,
                    theme::text_secondary(),
                )),
        )
        .into_any_element()
}

fn error_nombre(e: NombreInvalido) -> String {
    match e {
        NombreInvalido::Vacio => t!("asignacion.perfil.error_vacio").to_owned(),
        NombreInvalido::Largo => t!("asignacion.perfil.error_largo", n = a::NOMBRE_MAX),
        NombreInvalido::Caracteres => t!("asignacion.perfil.error_caracteres").to_owned(),
        NombreInvalido::Repetido => t!("asignacion.perfil.error_repetido").to_owned(),
    }
}

/// Conflicto, confirmación o nombre de perfil: en el centro, sobre un velo.
fn pregunta(p: &Pantalla, por_posicion: bool) -> AnyElement {
    let mut t = tarjeta()
        .id("asig-pregunta")
        .w(px(480.0))
        .on_click(|_: &ClickEvent, _w: &mut Window, cx: &mut App| cx.stop_propagation());
    let titulo = |s: String| {
        div()
            .text_size(px(theme::SIZE_HEADLINE))
            .font_weight(FontWeight(theme::WEIGHT_HEADLINE))
            .child(s)
    };
    let botones = div()
        .flex()
        .flex_wrap()
        .gap(px(theme::SP_2))
        .pt(px(theme::SP_2));
    if let Some(c) = &p.conflicto {
        let entrada = nombre_entrada(p, por_posicion, c.entrada);
        let otros = c
            .otros
            .iter()
            .map(|d| super::nombre_destino(*d))
            .collect::<Vec<_>>()
            .join(", ");
        let destino = super::nombre_destino(c.destino);
        let antes = p
            .mapa
            .entrada(c.destino)
            .map(|e| nombre_entrada(p, por_posicion, e).to_string());
        t = t
            .child(titulo(t!("asignacion.conflicto.titulo", entrada = entrada)))
            .child(texto(
                t!(
                    "asignacion.conflicto.texto",
                    otros = otros,
                    destino = destino
                ),
                theme::SIZE_BODY,
                theme::text_secondary(),
            ))
            .when_some(antes, |el, antes| {
                el.child(texto(
                    t!(
                        "asignacion.conflicto.intercambiar_ayuda",
                        otros = otros,
                        entrada = antes
                    ),
                    theme::SIZE_CAPTION,
                    theme::text_secondary(),
                ))
            })
            .child(texto(
                t!("asignacion.conflicto.mover_ayuda", otros = otros),
                theme::SIZE_CAPTION,
                theme::text_secondary(),
            ))
            .child(
                botones
                    .child(boton(
                        "asig-intercambiar",
                        t!("asignacion.conflicto.intercambiar"),
                        Foco::Intercambiar,
                        p.foco,
                        Tipo::Principal,
                        false,
                    ))
                    .child(boton(
                        "asig-mover",
                        t!("asignacion.conflicto.mover"),
                        Foco::Mover,
                        p.foco,
                        Tipo::Normal,
                        false,
                    ))
                    .child(boton(
                        "asig-no",
                        t!("asignacion.cancelar"),
                        Foco::No,
                        p.foco,
                        Tipo::Normal,
                        false,
                    )),
            );
    } else if let Some(c) = p.confirmar {
        let (pregunta, si) = match c {
            super::estado::Confirmar::Borrar => (
                t!(
                    "asignacion.perfil.borrar_pregunta",
                    nombre = p.perfil.clone().unwrap_or_default()
                ),
                t!("asignacion.perfil.borrar"),
            ),
            super::estado::Confirmar::Restablecer => (
                t!("asignacion.restablecer_pregunta").to_owned(),
                t!("asignacion.perfil.restablecer"),
            ),
        };
        t = t.child(titulo(pregunta)).child(
            botones
                .child(boton(
                    "asig-no",
                    t!("asignacion.cancelar"),
                    Foco::No,
                    p.foco,
                    Tipo::Normal,
                    false,
                ))
                .child(boton("asig-si", si, Foco::Si, p.foco, Tipo::Peligro, false)),
        );
    } else if let Some(n) = &p.nombrando {
        let campo = div()
            .flex()
            .items_center()
            .px(px(theme::SP_3))
            .py(px(theme::SP_2))
            .rounded(px(theme::RADIUS_MD))
            .bg(theme::surface())
            .border_2()
            .border_color(theme::accent_soft())
            .text_size(px(theme::SIZE_BODY))
            .child(format!("{}\u{258F}", n.texto));
        t = t
            .child(titulo(t!("asignacion.perfil.nombre_titulo").to_owned()))
            .child(campo)
            .when_some(n.error, |el, e| {
                el.child(texto(error_nombre(e), theme::SIZE_CAPTION, theme::danger()))
            })
            .child(texto(
                t!("asignacion.perfil.nombre_ayuda"),
                theme::SIZE_CAPTION,
                theme::text_secondary(),
            ))
            .child(
                botones
                    .child(boton(
                        "asig-nombre-listo",
                        t!("asignacion.perfil.guardar"),
                        Foco::NombreListo,
                        p.foco,
                        Tipo::Principal,
                        false,
                    ))
                    .child(boton(
                        "asig-no",
                        t!("asignacion.cancelar"),
                        Foco::No,
                        p.foco,
                        Tipo::Normal,
                        false,
                    )),
            );
    }
    div()
        .absolute()
        .inset_0()
        .bg(theme::backdrop())
        .flex()
        .items_center()
        .justify_center()
        .child(t)
        .into_any_element()
}
