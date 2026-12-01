//! Extra: editor de paletas (Ajustes → Apariencia → Tema de color → «Personalizar colores»).
//!
//! Parte del tema en uso. Cada color se cambia con el cuadro (saturación y brillo), la barra de
//! tono o escribiéndolo (hex, `rgb()`, `hsl()`, `hsv()` o un nombre de CSS, ver
//! [`chiaki_settings::temas::color`]); también con el teclado (flechas en el cuadro y en la
//! barra; con Mayús, de a más). El ajolote va según el acento, en uno de sus colores o en uno
//! libre. Al lado, la vista previa y el contraste (WCAG). «Guardar y usar» lo deja en la carpeta
//! de temas como un `.toml` de la comunidad (docs/TEMAS.md) y lo pone sin reiniciar; si se partió
//! de un tema de esa carpeta, se cambia ese mismo archivo.

use std::cell::Cell;
use std::rc::Rc;

use chiaki_i18n::t;
use chiaki_settings::temas::{self, color, comunidad, Tema};
use gpui::{
    canvas, div, linear_color_stop, linear_gradient, prelude::FluentBuilder as _, px, AnyElement,
    Bounds, Context, FocusHandle, FontWeight, Hsla, InteractiveElement as _, IntoElement as _,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement as _, Pixels, Point,
    StatefulInteractiveElement as _, Styled, Window,
};

use crate::app::AppShell;
use crate::components::{Button, ButtonVariant, Focos, TextField, ToastData, ToastKind};
use crate::mascota::{self, Pelaje, Pose, PELAJES};
use crate::theme;

/// Las claves de traducción de cada color, en el orden de [`comunidad::CLAVES`].
const NOMBRES: [&str; 14] = [
    "editor_tema.bg",
    "editor_tema.sidebar",
    "editor_tema.surface",
    "editor_tema.surface2",
    "editor_tema.accent",
    "editor_tema.accent_text",
    "editor_tema.accent_soft",
    "editor_tema.text_primary",
    "editor_tema.text_secondary",
    "editor_tema.text_disabled",
    "editor_tema.success",
    "editor_tema.warn",
    "editor_tema.danger",
    "editor_tema.info",
];
/// Los grupos de la lista (fondos, acento, texto, estados): desde y hasta en [`NOMBRES`].
const GRUPOS: [(usize, usize); 4] = [(0, 4), (4, 7), (7, 10), (10, 14)];
/// El color libre del ajolote, como si fuera uno más de la lista.
const AJOLOTE: usize = 14;
/// El color que se elige al abrir: el acento (lo que más se cambia).
const ACENTO: usize = 4;

/// Medidas del cuadro de color y de la barra de tono.
const ANCHO: f32 = 300.0;
const ALTO_CUADRO: f32 = 180.0;
const ALTO_TONO: f32 = 16.0;

// Focos (índices de `Estado::focos`): las filas de color van de 0 a `AJOLOTE`.
const FOCO_AJOLOTE: usize = 20;
const FOCO_CUADRO: usize = 40;
const FOCO_TONO: usize = 41;
const FOCO_GUARDAR: usize = 42;
const FOCO_CANCELAR: usize = 43;

/// De qué color va el ajolote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ajolote {
    /// Sale del acento (`ajolote = "acento"`).
    Acento,
    /// Uno de [`PELAJES`].
    Pelaje(&'static str),
    /// El color libre ([`Borrador::libre`]).
    Libre,
}

/// Qué se está arrastrando con el ratón.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Arrastre {
    Cuadro,
    Tono,
}

/// Lo que se está editando (sin nada de la ventana, para probarlo).
#[derive(Clone, Debug)]
struct Borrador {
    /// En el orden de [`comunidad::CLAVES`].
    colores: [u32; 14],
    ajolote: Ajolote,
    /// El color libre del ajolote.
    libre: u32,
    /// El color que se cambia: uno de `colores` o [`AJOLOTE`].
    elegido: usize,
    /// Tono (0–360), saturación y brillo del elegido. El tono va aparte del color para que no
    /// salte al pasar por el gris (que no tiene tono).
    hsv: (f32, f32, f32),
    /// Lo escrito en el campo del color.
    texto: String,
    /// Lo escrito no es un color.
    texto_malo: bool,
}

impl Borrador {
    /// Los colores de `base`. En uno `nuevo` el ajolote va según el acento (así se acomoda a la
    /// paleta); al cambiar uno de la carpeta queda el que tenía.
    fn de(base: &Tema, nuevo: bool) -> Self {
        let ajolote = match base.ajolote {
            _ if nuevo => Ajolote::Acento,
            comunidad::AJOLOTE_ACENTO => Ajolote::Acento,
            a if a.starts_with('#') => Ajolote::Libre,
            a => Ajolote::Pelaje(mascota::buscar(a).id),
        };
        let mut b = Self {
            colores: comunidad::colores_de(base),
            ajolote,
            libre: color::leer(base.ajolote).unwrap_or(base.accent),
            elegido: ACENTO,
            hsv: (0.0, 0.0, 0.0),
            texto: String::new(),
            texto_malo: false,
        };
        b.elegir(ACENTO);
        b
    }

    /// El color que se está cambiando.
    fn color(&self) -> u32 {
        if self.elegido == AJOLOTE {
            self.libre
        } else {
            self.colores[self.elegido]
        }
    }

    fn poner(&mut self, c: u32) {
        if self.elegido == AJOLOTE {
            self.libre = c;
        } else {
            self.colores[self.elegido] = c;
        }
    }

    /// Pasa a cambiar el color `i`.
    fn elegir(&mut self, i: usize) {
        self.elegido = i.min(AJOLOTE);
        let c = self.color();
        self.hsv = color::a_hsv(c);
        self.texto = color::texto(c);
        self.texto_malo = false;
    }

    /// El color elegido según tono, saturación y brillo (el cuadro, la barra o las flechas).
    fn con_hsv(&mut self, h: f32, s: f32, v: f32) {
        self.hsv = (h.clamp(0.0, 360.0), s.clamp(0.0, 1.0), v.clamp(0.0, 1.0));
        let c = color::de_hsv(self.hsv.0, self.hsv.1, self.hsv.2);
        self.poner(c);
        self.texto = color::texto(c);
        self.texto_malo = false;
    }

    /// Lo escrito en el campo: si es un color, cambia el elegido (devuelve si cambió). Si se
    /// escribió o pegó un color entero detrás del que había (el campo no se vacía solo), vale
    /// ese.
    fn escribir(&mut self, texto: String) -> bool {
        let anterior = std::mem::take(&mut self.texto);
        let texto = match texto.strip_prefix(anterior.as_str()) {
            Some(resto)
                if !anterior.is_empty()
                    && color::leer(&texto).is_none()
                    && color::leer(resto).is_some() =>
            {
                resto.trim().to_owned()
            }
            _ => texto,
        };
        self.texto = texto;
        match color::leer(&self.texto) {
            Some(c) => {
                let (h, s, v) = color::a_hsv(c);
                let h = if s > 0.0 { h } else { self.hsv.0 };
                self.hsv = (h, s, v);
                self.poner(c);
                self.texto_malo = false;
                true
            }
            None => {
                self.texto_malo = !self.texto.trim().is_empty();
                false
            }
        }
    }

    /// El `ajolote` del `.toml`.
    fn ajolote_texto(&self) -> String {
        match self.ajolote {
            Ajolote::Acento => comunidad::AJOLOTE_ACENTO.to_owned(),
            Ajolote::Pelaje(id) => id.to_owned(),
            Ajolote::Libre => color::texto(self.libre),
        }
    }

    /// El tema de la vista previa ([`temas::ID_BORRADOR`]). Queda para siempre: se rehace al
    /// soltar el ratón o al cambiar con el teclado, no en cada movimiento.
    fn tema(&self) -> &'static Tema {
        let c = self.colores;
        Box::leak(Box::new(Tema {
            id: temas::ID_BORRADOR,
            nombre: "",
            bg: c[0],
            sidebar: c[1],
            surface: c[2],
            surface2: c[3],
            accent: c[4],
            accent_text: c[5],
            accent_soft: c[6],
            text_primary: c[7],
            text_secondary: c[8],
            text_disabled: c[9],
            success: c[10],
            warn: c[11],
            danger: c[12],
            info: c[13],
            ajolote: comunidad::ajolote_de(&self.ajolote_texto())
                .unwrap_or(comunidad::AJOLOTE_ACENTO),
            comunidad: None,
        }))
    }
}

/// El editor abierto (en `AppShell::editor_tema`).
pub struct Estado {
    /// El tema del que se partió.
    base: &'static Tema,
    /// `base` es de la carpeta de temas: se guarda encima.
    editando: bool,
    nombre: String,
    b: Borrador,
    /// Se eligió el ajolote aquí: al guardar, el de Ajustes vuelve a «Según el tema» (si no, no
    /// se vería).
    ajolote_tocado: bool,
    arrastre: Option<Arrastre>,
    /// El tema de la vista previa (ver [`Borrador::tema`]).
    borrador: &'static Tema,
    /// Dónde quedaron el cuadro y la barra en la ventana (para el ratón).
    cuadro: Rc<Cell<Option<Bounds<Pixels>>>>,
    tono: Rc<Cell<Option<Bounds<Pixels>>>>,
    focos: Focos,
    foco_nombre: FocusHandle,
    foco_texto: FocusHandle,
    error: Option<String>,
    enfocar: bool,
}

impl Estado {
    /// Rehace la vista previa del ajolote con los colores de ahora.
    fn rehacer(&mut self) {
        let t = self.b.tema();
        temas::fijar_borrador(Some(t));
        self.borrador = t;
    }

    /// El ratón en `p` sobre el cuadro o la barra.
    fn arrastrar(&mut self, a: Arrastre, p: Point<Pixels>) {
        let celda = match a {
            Arrastre::Cuadro => &self.cuadro,
            Arrastre::Tono => &self.tono,
        };
        let Some(r) = celda.get() else {
            return;
        };
        let x = ((p.x - r.origin.x) / r.size.width).clamp(0.0, 1.0);
        let y = ((p.y - r.origin.y) / r.size.height).clamp(0.0, 1.0);
        let (h, s, v) = self.b.hsv;
        match a {
            Arrastre::Cuadro => self.b.con_hsv(h, x, 1.0 - y),
            Arrastre::Tono => self.b.con_hsv(x * 360.0, s, v),
        }
    }

    /// El ajolote de la vista previa: el de la paleta; si no se tocó y en Ajustes hay uno fijo,
    /// ese (es el que se va a ver).
    fn pelaje(&self) -> &'static Pelaje {
        if self.ajolote_tocado {
            mascota::del_tema(self.borrador)
        } else {
            mascota::pelaje_de(self.borrador)
        }
    }
}

// ---------------------------------------------------------------------------
// Abrir, cerrar y guardar
// ---------------------------------------------------------------------------

/// Abre el editor con el tema en uso.
pub fn abrir(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    let base = temas::buscar(theme::actual().id);
    let editando = comunidad::es_de_la_carpeta(base, &comunidad::carpeta());
    let nombre: String = if editando {
        base.nombre.to_owned()
    } else {
        t!("editor_tema.nombre_nuevo", base = theme::actual().nombre_visible())
    };
    let b = Borrador::de(base, !editando);
    let borrador = b.tema();
    temas::fijar_borrador(Some(borrador));
    shell.editor_tema = Some(Estado {
        base,
        editando,
        nombre: nombre.chars().take(comunidad::MAX_TEXTO).collect(),
        b,
        ajolote_tocado: false,
        arrastre: None,
        borrador,
        cuadro: Rc::default(),
        tono: Rc::default(),
        focos: Focos::default(),
        foco_nombre: crate::components::foco(cx),
        foco_texto: crate::components::foco(cx),
        error: None,
        enfocar: true,
    });
    cx.notify();
}

/// Cierra el editor sin guardar (Cancelar, Esc).
pub fn cerrar(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    shell.editor_tema = None;
    temas::fijar_borrador(None);
    cx.notify();
}

/// Guarda la paleta en la carpeta de temas y la pone.
fn guardar(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    let Some(e) = shell.editor_tema.as_mut() else {
        return;
    };
    let nombre = e.nombre.trim().to_owned();
    if nombre.is_empty() {
        e.error = Some(t!("editor_tema.falta_nombre").to_owned());
        cx.notify();
        return;
    }
    let editado = comunidad::Editado {
        nombre: nombre.clone(),
        ajolote: e.b.ajolote_texto(),
        colores: e.b.colores,
    };
    let id = match comunidad::guardar_editado(&editado, e.base, &comunidad::carpeta()) {
        Ok(id) => id,
        Err(err) => {
            tracing::warn!("theme editor: could not save the palette: {err}");
            e.error = Some(t!("editor_tema.error_guardar", error = err));
            cx.notify();
            return;
        }
    };
    let tocado = e.ajolote_tocado;
    cerrar(shell, cx);
    let informe = theme::cargar_comunidad();
    crate::temas_comunidad::avisar(shell, &informe, cx);
    theme::usar(&id);
    let fijo = mascota::elegido().is_some();
    if tocado && fijo {
        mascota::usar(mascota::SEGUN_TEMA);
    }
    let r = shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .update(|s| {
            s.set_plus_tema(id.clone());
            if tocado && fijo {
                s.set_plus_ajolote(String::new());
            }
        });
    if let Err(err) = r {
        tracing::warn!("theme editor: could not save the setting: {err}");
    }
    tracing::info!("theme editor: palette `{id}` saved and in use");
    shell.push_toast(
        ToastData::new(
            ToastKind::Success,
            t!("editor_tema.guardado", nombre = nombre),
        ),
        cx,
    );
    cx.notify();
}

// ---------------------------------------------------------------------------
// La pantalla
// ---------------------------------------------------------------------------

fn hsla(c: u32) -> Hsla {
    gpui::rgb(c).into()
}

/// Un cuadradito del color `c`.
fn muestra(c: u32, lado: f32) -> gpui::Div {
    div()
        .flex_none()
        .size(px(lado))
        .rounded(px(lado * 0.3))
        .bg(hsla(c))
        .border_1()
        .border_color(theme::outline())
}

fn rotulo(s: impl Into<gpui::SharedString>) -> gpui::Div {
    div()
        .text_size(px(theme::SIZE_HEADLINE))
        .font_weight(FontWeight(theme::WEIGHT_HEADLINE))
        .text_color(theme::text_primary())
        .child(s.into())
}

fn tarjeta() -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(theme::SP_3))
        .p(px(theme::SP_4))
        .rounded(px(theme::RADIUS_LG))
        .bg(theme::surface())
}

/// La capa del editor (tapa todo, como «¿Quién juega?»).
pub fn capa(shell: &mut AppShell, window: &mut Window, cx: &mut Context<AppShell>) -> AnyElement {
    let Some(e) = shell.editor_tema.as_mut() else {
        return div().into_any_element();
    };
    if std::mem::take(&mut e.enfocar) {
        let foco = e.focos.de(e.b.elegido, cx);
        window.defer(cx, move |window, _| foco.focus(window));
    }
    let titulo = div()
        .flex()
        .flex_col()
        .gap(px(theme::SP_1))
        .child(
            div()
                .text_size(px(theme::SIZE_DISPLAY))
                .font_weight(FontWeight(theme::WEIGHT_DISPLAY))
                .text_color(theme::text_primary())
                .child(t!("editor_tema.personalizar")),
        )
        .child(
            div()
                .text_size(px(theme::SIZE_BODY))
                .text_color(theme::text_secondary())
                .child(if e.editando {
                    t!("editor_tema.desc_editar", base = e.base.nombre)
                } else {
                    t!(
                        "editor_tema.desc_nuevo",
                        base = theme::paletas()
                            .iter()
                            .find(|p| p.id == e.base.id)
                            .map_or(e.base.nombre, |p| p.nombre_visible())
                    )
                }),
        );
    let izquierda = div()
        .flex_1()
        .min_w(px(340.0))
        .flex()
        .flex_col()
        .gap(px(theme::SP_4))
        .child(campo_nombre(e, cx))
        .child(lista(e, cx))
        .child(ajolotes(e, cx));
    let derecha = div()
        .flex_none()
        .w(px(ANCHO + 2.0 * theme::SP_4))
        .flex()
        .flex_col()
        .gap(px(theme::SP_4))
        .child(selector(e, cx))
        .child(vista_previa(e))
        .child(contraste(e));
    let foco_guardar = e.focos.de(FOCO_GUARDAR, cx);
    let foco_cancelar = e.focos.de(FOCO_CANCELAR, cx);
    let error = e.error.clone();
    let pie = div()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(theme::SP_3))
        .when_some(error, |el, error| {
            el.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(theme::SIZE_BODY))
                    .text_color(theme::danger())
                    .child(error),
            )
        })
        .child(
            Button::new("editor-tema-cancelar", t!("common.cancel"))
                .variant(ButtonVariant::Ghost)
                .focus_handle(foco_cancelar)
                .on_click(cx.listener(|shell, _, _, cx| cerrar(shell, cx))),
        )
        .child(
            Button::new("editor-tema-guardar", t!("editor_tema.guardar"))
                .variant(ButtonVariant::Primary)
                .focus_handle(foco_guardar)
                .on_click(cx.listener(|shell, _, _, cx| guardar(shell, cx))),
        );
    div()
        .id("editor-tema")
        .absolute()
        .inset_0()
        .occlude()
        .bg(theme::bg())
        .overflow_y_scroll()
        // El arrastre sigue aunque el ratón salga del cuadro; al soltar se rehace el ajolote.
        .on_mouse_move(cx.listener(|shell, ev: &MouseMoveEvent, _, cx| {
            let Some(e) = shell.editor_tema.as_mut() else {
                return;
            };
            let Some(a) = e.arrastre else {
                return;
            };
            if ev.pressed_button == Some(MouseButton::Left) {
                e.arrastrar(a, ev.position);
            } else {
                e.arrastre = None;
                e.rehacer();
            }
            cx.notify();
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|shell, _, _, cx| {
                if let Some(e) = shell.editor_tema.as_mut() {
                    if e.arrastre.take().is_some() {
                        e.rehacer();
                        cx.notify();
                    }
                }
            }),
        )
        .child(
            div()
                .w_full()
                .max_w(px(1180.0))
                .mx_auto()
                .flex()
                .flex_col()
                .gap(px(theme::SP_5))
                .px(px(theme::SP_6))
                .py(px(theme::SP_5))
                .child(titulo)
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_start()
                        .gap(px(theme::SP_5))
                        .child(izquierda)
                        .child(derecha),
                )
                .child(pie),
        )
        .into_any_element()
}

fn campo_nombre(e: &mut Estado, cx: &mut Context<AppShell>) -> AnyElement {
    let weak = cx.entity().downgrade();
    div()
        .flex()
        .flex_col()
        .gap(px(theme::SP_2))
        .child(rotulo(t!("editor_tema.nombre")))
        .child(
            TextField::new("editor-tema-nombre")
                .value(e.nombre.clone())
                .width(340.0)
                .focus_handle(e.foco_nombre.clone())
                .on_change(move |v, _, cx| {
                    let v: String = v.chars().take(comunidad::MAX_TEXTO).collect();
                    let _ = weak.update(cx, |shell, cx| {
                        if let Some(e) = shell.editor_tema.as_mut() {
                            e.nombre = v;
                            e.error = None;
                        }
                        cx.notify();
                    });
                }),
        )
        .into_any_element()
}

/// Una fila de la lista: la muestra, el nombre y el hex; elegirla la pone en el cuadro.
fn fila(e: &mut Estado, i: usize, cx: &mut Context<AppShell>) -> AnyElement {
    let foco = e.focos.de(i, cx);
    let elegida = e.b.elegido == i;
    let c = if i == AJOLOTE { e.b.libre } else { e.b.colores[i] };
    let nombre = if i == AJOLOTE {
        t!("editor_tema.ajolote_libre")
    } else {
        chiaki_i18n::t(NOMBRES[i])
    };
    div()
        .id(("editor-tema-fila", i))
        .track_focus(&foco)
        .cursor_pointer()
        .flex()
        .items_center()
        .gap(px(theme::SP_3))
        .px(px(theme::SP_3))
        .py(px(6.0))
        .rounded(px(theme::RADIUS_MD))
        .border_2()
        .border_color(if elegida {
            theme::accent()
        } else {
            gpui::transparent_black()
        })
        .when(elegida, |el| el.bg(theme::surface2()))
        .hover(|s| s.bg(theme::surface2()))
        .focus(|s| s.border_color(theme::text_primary()))
        .on_click(cx.listener(move |shell, _, _, cx| {
            if let Some(e) = shell.editor_tema.as_mut() {
                e.b.elegir(i);
            }
            cx.notify();
        }))
        .child(muestra(c, 26.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(theme::SIZE_BODY))
                .text_color(theme::text_primary())
                .child(nombre),
        )
        .child(
            div()
                .flex_none()
                .text_size(px(theme::SIZE_CAPTION))
                .text_color(theme::text_secondary())
                .child(color::texto(c)),
        )
        .into_any_element()
}

/// Los 14 colores, en sus grupos.
fn lista(e: &mut Estado, cx: &mut Context<AppShell>) -> AnyElement {
    let grupos: Vec<AnyElement> = GRUPOS
        .iter()
        .map(|&(desde, hasta)| {
            let filas: Vec<AnyElement> = (desde..hasta).map(|i| fila(e, i, cx)).collect();
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .children(filas)
                .into_any_element()
        })
        .collect();
    tarjeta().gap(px(theme::SP_2)).children(grupos).into_any_element()
}

/// El color del ajolote: según el acento, uno de los de siempre o uno libre.
fn ajolotes(e: &mut Estado, cx: &mut Context<AppShell>) -> AnyElement {
    let tema = e.borrador;
    let opciones: Vec<(Ajolote, &'static Pelaje, &'static str)> =
        std::iter::once((
            Ajolote::Acento,
            mascota::libre(tema.accent),
            t!("editor_tema.ajolote_acento"),
        ))
        .chain(
            PELAJES
                .iter()
                .map(|p| (Ajolote::Pelaje(p.id), p, chiaki_i18n::t(p.nombre))),
        )
        .chain(std::iter::once((
            Ajolote::Libre,
            mascota::libre(e.b.libre),
            t!("editor_tema.ajolote_libre"),
        )))
        .collect();
    let chips: Vec<AnyElement> = opciones
        .into_iter()
        .enumerate()
        .map(|(k, (opcion, pelaje, nombre))| {
            let foco = e.focos.de(FOCO_AJOLOTE + k, cx);
            let elegido = e.b.ajolote == opcion;
            div()
                .id(("editor-tema-ajolote", k))
                .track_focus(&foco)
                .cursor_pointer()
                .w(px(92.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(theme::SP_1))
                .p(px(6.0))
                .rounded(px(12.0))
                .border_2()
                .border_color(if elegido {
                    theme::accent()
                } else {
                    gpui::transparent_black()
                })
                .when(elegido, |el| el.bg(theme::surface2()))
                .hover(|s| s.bg(theme::surface2()))
                .focus(|s| s.border_color(theme::text_primary()))
                .on_click(cx.listener(move |shell, _, _, cx| {
                    if let Some(e) = shell.editor_tema.as_mut() {
                        e.b.ajolote = opcion;
                        e.ajolote_tocado = true;
                        if opcion == Ajolote::Libre {
                            e.b.elegir(AJOLOTE);
                        } else if e.b.elegido == AJOLOTE {
                            e.b.elegir(ACENTO);
                        }
                        e.rehacer();
                    }
                    cx.notify();
                }))
                .child(mascota::imagen_con(Pose::Cabeza, tema, pelaje, 54.0, 36.0))
                .child(
                    div()
                        .max_w_full()
                        .truncate()
                        .text_size(px(theme::SIZE_CAPTION))
                        .text_color(if elegido {
                            theme::text_primary()
                        } else {
                            theme::text_secondary()
                        })
                        .child(nombre),
                )
                .into_any_element()
        })
        .collect();
    let libre = (e.b.ajolote == Ajolote::Libre).then(|| fila(e, AJOLOTE, cx));
    tarjeta()
        .child(rotulo(t!("mascot.color")))
        .child(div().flex().flex_wrap().gap(px(theme::SP_2)).children(chips))
        .children(libre)
        .into_any_element()
}

/// El cuadro de color, la barra de tono y el campo para escribirlo.
fn selector(e: &mut Estado, cx: &mut Context<AppShell>) -> AnyElement {
    let (h, s, v) = e.b.hsv;
    let actual = e.b.color();
    let puro = hsla(color::de_hsv(h, 1.0, 1.0));
    let blanco = Hsla { h: 0.0, s: 0.0, l: 1.0, a: 1.0 };
    let negro = Hsla { h: 0.0, s: 0.0, l: 0.0, a: 1.0 };
    let foco_cuadro = e.focos.de(FOCO_CUADRO, cx);
    let foco_tono = e.focos.de(FOCO_TONO, cx);
    let celda_cuadro = e.cuadro.clone();
    let celda_tono = e.tono.clone();
    let nombre = if e.b.elegido == AJOLOTE {
        t!("editor_tema.ajolote_libre")
    } else {
        chiaki_i18n::t(NOMBRES[e.b.elegido])
    };
    let cuadro = div()
        .id("editor-tema-cuadro")
        .debug_selector(|| "editor-tema-cuadro".into())
        .track_focus(&foco_cuadro)
        .relative()
        .w(px(ANCHO))
        .h(px(ALTO_CUADRO))
        .rounded(px(theme::RADIUS_MD))
        .border_2()
        .border_color(theme::outline())
        .focus(|st| st.border_color(theme::text_primary()))
        .cursor_pointer()
        .bg(puro)
        .child(
            div().absolute().inset_0().rounded(px(8.0)).bg(linear_gradient(
                90.0,
                linear_color_stop(blanco, 0.0),
                linear_color_stop(Hsla { a: 0.0, ..blanco }, 1.0),
            )),
        )
        .child(
            div().absolute().inset_0().rounded(px(8.0)).bg(linear_gradient(
                180.0,
                linear_color_stop(Hsla { a: 0.0, ..negro }, 0.0),
                linear_color_stop(negro, 1.0),
            )),
        )
        .child(
            canvas(move |b, _, _| celda_cuadro.set(Some(b)), |_, _, _, _| {})
                .absolute()
                .size_full(),
        )
        .child(
            div()
                .absolute()
                .left(px(s * (ANCHO - 4.0) - 9.0))
                .top(px((1.0 - v) * (ALTO_CUADRO - 4.0) - 9.0))
                .size(px(18.0))
                .rounded_full()
                .border_2()
                .border_color(blanco)
                .bg(hsla(actual)),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|shell, ev: &MouseDownEvent, window, cx| {
                if let Some(e) = shell.editor_tema.as_mut() {
                    e.arrastre = Some(Arrastre::Cuadro);
                    e.arrastrar(Arrastre::Cuadro, ev.position);
                    e.focos.de(FOCO_CUADRO, cx).focus(window);
                }
                cx.notify();
            }),
        )
        .on_key_down(cx.listener(|shell, ev: &KeyDownEvent, _, cx| {
            let Some(e) = shell.editor_tema.as_mut() else {
                return;
            };
            let paso = if ev.keystroke.modifiers.shift { 0.1 } else { 0.02 };
            let (h, s, v) = e.b.hsv;
            let nuevo = match ev.keystroke.key.as_str() {
                "left" => (s - paso, v),
                "right" => (s + paso, v),
                "up" => (s, v + paso),
                "down" => (s, v - paso),
                _ => return,
            };
            e.b.con_hsv(h, nuevo.0, nuevo.1);
            e.rehacer();
            cx.stop_propagation();
            cx.notify();
        }));
    let tonos: Vec<gpui::Div> = (0..6)
        .map(|i| {
            let a = hsla(color::de_hsv(i as f32 * 60.0, 1.0, 1.0));
            let b = hsla(color::de_hsv((i + 1) as f32 * 60.0, 1.0, 1.0));
            div().flex_1().h_full().bg(linear_gradient(
                90.0,
                linear_color_stop(a, 0.0),
                linear_color_stop(b, 1.0),
            ))
        })
        .collect();
    let barra = div()
        .id("editor-tema-tono")
        .debug_selector(|| "editor-tema-tono".into())
        .track_focus(&foco_tono)
        .relative()
        .w(px(ANCHO))
        .h(px(ALTO_TONO + 4.0))
        .rounded(px(9.0))
        .border_2()
        .border_color(gpui::transparent_black())
        .focus(|st| st.border_color(theme::text_primary()))
        .cursor_pointer()
        .child(
            div()
                .size_full()
                .rounded(px(7.0))
                .overflow_hidden()
                .flex()
                .children(tonos),
        )
        .child(
            canvas(move |b, _, _| celda_tono.set(Some(b)), |_, _, _, _| {})
                .absolute()
                .size_full(),
        )
        .child(
            div()
                .absolute()
                .top(px(-4.0))
                .left(px(h / 360.0 * (ANCHO - 4.0) - 5.0))
                .w(px(10.0))
                .h(px(ALTO_TONO + 8.0))
                .rounded(px(5.0))
                .border_2()
                .border_color(blanco)
                .bg(puro),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|shell, ev: &MouseDownEvent, window, cx| {
                if let Some(e) = shell.editor_tema.as_mut() {
                    e.arrastre = Some(Arrastre::Tono);
                    e.arrastrar(Arrastre::Tono, ev.position);
                    e.focos.de(FOCO_TONO, cx).focus(window);
                }
                cx.notify();
            }),
        )
        .on_key_down(cx.listener(|shell, ev: &KeyDownEvent, _, cx| {
            let Some(e) = shell.editor_tema.as_mut() else {
                return;
            };
            let paso = if ev.keystroke.modifiers.shift { 15.0 } else { 3.0 };
            let (h, s, v) = e.b.hsv;
            let h = match ev.keystroke.key.as_str() {
                "left" | "down" => h - paso,
                "right" | "up" => h + paso,
                _ => return,
            };
            e.b.con_hsv(h, s, v);
            e.rehacer();
            cx.stop_propagation();
            cx.notify();
        }));
    let weak = cx.entity().downgrade();
    let malo = e.b.texto_malo;
    tarjeta()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(theme::SP_2))
                .child(muestra(actual, 22.0))
                .child(rotulo(nombre).flex_1().min_w_0().truncate()),
        )
        .child(cuadro)
        .child(barra)
        .child(
            TextField::new("editor-tema-texto")
                .value(e.b.texto.clone())
                .width(ANCHO)
                .focus_handle(e.foco_texto.clone())
                .on_change(move |v, _, cx| {
                    let v = v.to_string();
                    let _ = weak.update(cx, |shell, cx| {
                        if let Some(e) = shell.editor_tema.as_mut() {
                            if e.b.escribir(v) {
                                e.rehacer();
                            }
                        }
                        cx.notify();
                    });
                }),
        )
        .child(
            div()
                .text_size(px(theme::SIZE_CAPTION))
                .text_color(if malo {
                    theme::danger()
                } else {
                    theme::text_secondary()
                })
                .child(if malo {
                    t!("editor_tema.color_invalido")
                } else {
                    t!("editor_tema.color_formatos")
                }),
        )
        .into_any_element()
}

/// Una ventana de Axolot en chiquito con los colores de la paleta.
fn vista_previa(e: &Estado) -> AnyElement {
    let c = e.b.colores;
    let col = |i: usize| hsla(c[i]);
    let pelaje = e.pelaje();
    let punto = |i: usize| div().size(px(10.0)).rounded_full().bg(col(i));
    let barra = div()
        .flex_none()
        .w(px(58.0))
        .h_full()
        .bg(col(1))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(10.0))
        .pt(px(10.0))
        .child(mascota::imagen_con(Pose::Cabeza, e.borrador, pelaje, 42.0, 28.0))
        .child(div().size(px(28.0)).rounded(px(8.0)).bg(col(4)))
        .child(div().size(px(28.0)).rounded(px(8.0)).bg(col(3)))
        .child(div().w(px(26.0)).h(px(5.0)).rounded_full().bg(col(9)));
    let consola = div()
        .rounded(px(12.0))
        .bg(col(2))
        .p(px(10.0))
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(div().flex_none().size(px(34.0)).rounded(px(9.0)).bg(col(3)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(theme::SIZE_BODY))
                        .font_weight(FontWeight(theme::WEIGHT_TITLE))
                        .text_color(col(7))
                        .child("PS5"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .child(punto(10))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(theme::SIZE_CAPTION))
                                .text_color(col(8))
                                .child(t!("inicio.linea_lista")),
                        ),
                ),
        );
    let botones = div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .px(px(14.0))
                .py(px(6.0))
                .rounded(px(9.0))
                .bg(col(4))
                .text_size(px(theme::SIZE_BODY))
                .font_weight(FontWeight(theme::WEIGHT_TITLE))
                .text_color(col(5))
                .child(t!("inicio.jugar")),
        )
        .child(
            div()
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(9.0))
                .bg(col(3))
                .text_size(px(theme::SIZE_CAPTION))
                .text_color(col(6))
                .child(t!("common.status.standby")),
        );
    let estados = div()
        .flex()
        .gap(px(6.0))
        .children((10..14).map(|i| div().w(px(30.0)).h(px(8.0)).rounded_full().bg(col(i))));
    let ventana = div()
        .relative()
        .h(px(200.0))
        .rounded(px(12.0))
        .overflow_hidden()
        .border_1()
        .border_color(theme::outline())
        .bg(col(0))
        .flex()
        .child(barra)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .p(px(12.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(consola)
                .child(botones)
                .child(estados),
        )
        .child(
            div()
                .absolute()
                .right(px(4.0))
                .bottom(px(2.0))
                .child(mascota::imagen_con(Pose::Cuerpo, e.borrador, pelaje, 76.0, 76.0)),
        );
    tarjeta()
        .child(rotulo(t!("editor_tema.vista_previa")))
        .child(ventana)
        .into_any_element()
}

/// Los pares que tienen que leerse bien, con su contraste.
fn contraste(e: &Estado) -> AnyElement {
    let c = e.b.colores;
    let filas: Vec<AnyElement> = comunidad::CONTRASTES
        .iter()
        .map(|&(a, b, minimo)| {
            let valor = temas::contraste(c[a], c[b]);
            let bien = valor >= minimo;
            div()
                .flex()
                .items_center()
                .gap(px(theme::SP_2))
                .child(
                    div()
                        .flex_none()
                        .w(px(36.0))
                        .h(px(26.0))
                        .rounded(px(7.0))
                        .border_1()
                        .border_color(theme::outline())
                        .bg(hsla(c[b]))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(theme::SIZE_BODY))
                        .font_weight(FontWeight(theme::WEIGHT_TITLE))
                        .text_color(hsla(c[a]))
                        .child("Aa"),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(theme::SIZE_CAPTION))
                                .text_color(theme::text_primary())
                                .child(t!(
                                    "editor_tema.sobre",
                                    a = chiaki_i18n::t(NOMBRES[a]),
                                    b = chiaki_i18n::t(NOMBRES[b])
                                )),
                        )
                        .when(!bien, |el| {
                            el.child(
                                div()
                                    .text_size(px(theme::SIZE_CAPTION))
                                    .text_color(theme::warn())
                                    .child(t!(
                                        "editor_tema.contraste_bajo",
                                        minimo = format!("{minimo:.1}")
                                    )),
                            )
                        }),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .text_size(px(theme::SIZE_BODY))
                        .font_weight(FontWeight(theme::WEIGHT_TITLE))
                        .text_color(if bien { theme::success() } else { theme::warn() })
                        .child(if bien {
                            crate::icons::icon(crate::icons::paths::CHECK, 14.0, theme::success())
                                .into_any_element()
                        } else {
                            crate::icons::icon(crate::icons::paths::INFO, 14.0, theme::warn())
                                .into_any_element()
                        })
                        .child(format!("{valor:.1}:1")),
                )
                .into_any_element()
        })
        .collect();
    tarjeta()
        .child(rotulo(t!("editor_tema.contraste")))
        .children(filas)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vice() -> &'static Tema {
        temas::buscar("vice")
    }

    /// En una ventana de verdad (de prueba): se abre sobre Ajustes, el clic y el arrastre en el
    /// cuadro cambian el acento, las flechas en la barra cambian el tono, al soltar se rehace la
    /// vista previa y Esc cierra sin guardar.
    #[gpui::test]
    fn el_editor_responde_al_raton_y_al_teclado(cx: &mut gpui::TestAppContext) {
        let base = std::env::temp_dir().join(format!(
            "axolot-editor-tema-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&base).unwrap();
        let mut s = chiaki_settings::settings::Settings::open_at(
            chiaki_settings::settings::SettingsPaths {
                settings: base.join("settings.ini"),
                default_settings: base.join("settings.default.ini"),
                placebo: base.join("placebo_render_params.ini"),
                base: base.clone(),
            },
        )
        .unwrap();
        s.set_plus_bienvenida_hecha(true);
        let settings = std::sync::Arc::new(std::sync::Mutex::new(s));
        let backend = crate::backend::Backend::de_prueba(settings);
        let (shell, vcx) = cx.add_window_view(|_, cx| AppShell::new(backend, cx));
        vcx.simulate_resize(gpui::size(px(1280.0), px(1600.0)));
        vcx.update(|_, cx| {
            shell.update(cx, |s, cx| {
                s.navigate(crate::app::Route::Settings, cx);
                s.transition = None;
                abrir(s, cx);
            })
        });
        vcx.run_until_parked();
        let acento = |vcx: &mut gpui::VisualTestContext| {
            vcx.update(|_, cx| shell.read(cx).editor_tema.as_ref().map(|e| e.b.colores[ACENTO]))
        };
        let antes = acento(vcx).expect("abierto");
        let m = gpui::Modifiers::default();
        let cuadro = vcx.debug_bounds("editor-tema-cuadro").expect("se dibuja el cuadro");
        // Arriba a la derecha: el tono puro (saturación y brillo al máximo).
        let esquina = gpui::point(cuadro.right() - px(3.0), cuadro.top() + px(3.0));
        vcx.simulate_mouse_move(esquina, None, m);
        vcx.simulate_mouse_down(esquina, gpui::MouseButton::Left, m);
        vcx.run_until_parked();
        let puro = acento(vcx).unwrap();
        let (_, s, v) = color::a_hsv(puro);
        assert!(s > 0.97 && v > 0.97, "{puro:06X} (antes {antes:06X})");
        // Arrastrar hasta abajo (aunque se salga del cuadro): negro.
        let abajo = gpui::point(cuadro.center().x, cuadro.bottom() + px(40.0));
        vcx.simulate_mouse_move(abajo, Some(gpui::MouseButton::Left), m);
        vcx.run_until_parked();
        assert_eq!(acento(vcx), Some(0x000000));
        // Al soltar, la vista previa toma el color.
        vcx.simulate_mouse_up(abajo, gpui::MouseButton::Left, m);
        vcx.run_until_parked();
        let previa = vcx.update(|_, cx| shell.read(cx).editor_tema.as_ref().unwrap().borrador.accent);
        assert_eq!(previa, 0x000000);
        assert_eq!(temas::encontrar(temas::ID_BORRADOR).map(|t| t.accent), Some(0x000000));
        // Teclado: en la barra de tono, la flecha cambia el tono (con brillo, para que se note).
        vcx.update(|w, cx| {
            shell.update(cx, |s, cx| {
                let e = s.editor_tema.as_mut().unwrap();
                e.b.con_hsv(0.0, 1.0, 1.0);
                e.focos.de(FOCO_TONO, cx).focus(w);
            })
        });
        vcx.run_until_parked();
        vcx.simulate_keystrokes("right");
        vcx.run_until_parked();
        let h = vcx.update(|_, cx| shell.read(cx).editor_tema.as_ref().unwrap().b.hsv.0);
        assert!((h - 3.0).abs() < 0.01, "tono {h}");
        // Esc cierra sin guardar y quita el borrador.
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        assert!(vcx.update(|_, cx| shell.read(cx).editor_tema.is_none()));
        assert!(temas::encontrar(temas::ID_BORRADOR).is_none());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn cada_color_tiene_nombre() {
        assert_eq!(NOMBRES.len(), comunidad::CLAVES.len());
        for (k, clave) in NOMBRES.iter().zip(comunidad::CLAVES) {
            assert_eq!(k.strip_prefix("editor_tema."), Some(clave));
            assert_ne!(chiaki_i18n::t(k), *k, "falta {k} en locales/en");
        }
        assert_eq!(GRUPOS.first().map(|g| g.0), Some(0));
        assert_eq!(GRUPOS.last().map(|g| g.1), Some(NOMBRES.len()));
        assert!(GRUPOS.windows(2).all(|w| w[0].1 == w[1].0));
    }

    #[test]
    fn empieza_en_el_acento_y_con_el_ajolote_del_acento() {
        let b = Borrador::de(vice(), true);
        assert_eq!(b.elegido, ACENTO);
        assert_eq!(b.color(), vice().accent);
        assert_eq!(b.texto, color::texto(vice().accent));
        assert_eq!(b.ajolote, Ajolote::Acento);
        // Uno de la carpeta conserva su ajolote.
        assert_eq!(Borrador::de(vice(), false).ajolote, Ajolote::Pelaje("rosa"));
    }

    #[test]
    fn escribir_un_color() {
        let mut b = Borrador::de(vice(), true);
        assert!(b.escribir("hsl(120 100% 25%)".into()));
        assert_eq!(b.colores[ACENTO], 0x008000);
        assert!(!b.texto_malo);
        // A medio escribir: no cambia nada y avisa.
        assert!(!b.escribir("rgb(1".into()));
        assert!(b.texto_malo);
        assert_eq!(b.colores[ACENTO], 0x008000);
        // Un color entero pegado detrás del que había vale solo.
        b.elegir(0);
        let antes = b.texto.clone();
        assert!(b.escribir(format!("{antes}#102030")));
        assert_eq!((b.colores[0], b.texto.as_str()), (0x102030, "#102030"));
        // Vacío no es un error (se está por escribir otro).
        assert!(!b.escribir(String::new()));
        assert!(!b.texto_malo);
    }

    #[test]
    fn el_tono_no_salta_en_el_gris() {
        let mut b = Borrador::de(vice(), true);
        b.con_hsv(200.0, 1.0, 1.0);
        assert!(b.escribir("#808080".into()));
        assert_eq!(b.hsv.0, 200.0, "el gris no tiene tono: queda el de antes");
        b.con_hsv(b.hsv.0, 1.0, 1.0);
        assert_eq!(b.colores[ACENTO], color::de_hsv(200.0, 1.0, 1.0));
    }

    #[test]
    fn el_ajolote_libre_se_edita_aparte() {
        let mut b = Borrador::de(vice(), true);
        let acento = b.colores[ACENTO];
        b.ajolote = Ajolote::Libre;
        b.elegir(AJOLOTE);
        assert!(b.escribir("#00AA55".into()));
        assert_eq!(b.libre, 0x00AA55);
        assert_eq!(b.colores[ACENTO], acento, "no toca los colores del tema");
        assert_eq!(b.ajolote_texto(), "#00AA55");
        let t = b.tema();
        assert_eq!((t.id, t.ajolote), (temas::ID_BORRADOR, "#00aa55"));
        assert_eq!(mascota::del_tema(t).id, "c-00aa55");
        b.ajolote = Ajolote::Acento;
        assert_eq!(mascota::del_tema(b.tema()).id, format!("c-{acento:06x}"));
    }
}
