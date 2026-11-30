//! Extra (rediseño): «¿Quién juega?». Elegir perfil, «Hola, X» mientras se abre, crear uno
//! nuevo (nombre, color del ajolote y de dónde copiar los ajustes), editarlo o borrarlo, y el
//! invitado («Solo capturadora»). Se dibuja a pantalla completa mientras `shell.quien_juega`
//! esté puesto; la lógica (metadatos y cambiar de perfil) está en `crate::perfiles`.
//!
//! Sin PIN: se entra directo a cualquier perfil (la consola ya pide el suyo, si tiene).

use chiaki_i18n::t;
use gpui::{
    div, prelude::FluentBuilder as _, px, AnyElement, AsyncApp, Context, FocusHandle, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, PathPromptOptions, SharedString,
    StatefulInteractiveElement as _, Styled, StyledImage as _, WeakEntity, Window,
};

use crate::app::AppShell;
use crate::barra::avatar;
use crate::components::{Button, ButtonVariant, Dialog, DialogButton, Focos, Select, TextField};
use crate::icons;
use crate::mascota::{self, Pose};
use crate::perfiles::{self, Borrador, Icono, Perfil};
use crate::theme;

/// Qué pantalla se ve.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Vista {
    Elegir,
    /// Entrando a `nombre` (`listo` = ya se abrió).
    Hola {
        nombre: String,
        listo: bool,
    },
    /// Crear o editar (el borrador está en [`Estado::borrador`]).
    Formulario,
    Administrar,
}

pub struct Estado {
    pub vista: Vista,
    /// Lo que está mal en el formulario (el nombre).
    error: Option<&'static str>,
    pub borrador: Borrador,
    /// El formulario se abrió desde «Administrar perfiles» (Atrás vuelve ahí).
    desde_administrar: bool,
    /// Qué tiene cada perfil (para sus etiquetas), leído una vez al abrir.
    resumenes: Option<Vec<(String, perfiles::Resumen)>>,
    /// En «Elegir», la tarjeta del perfil abierto (ahí va el foco al entrar).
    indice_actual: usize,
    /// Se está preparando la imagen elegida para el ícono.
    preparando: bool,
    /// La lista de «Al abrir» está abierta.
    al_abrir_abierto: bool,
    focos: Focos,
    foco_nombre: FocusHandle,
    enfocar: bool,
}

impl Estado {
    fn new(vista: Vista, cx: &mut Context<AppShell>) -> Self {
        Self {
            vista,
            error: None,
            borrador: Borrador::default(),
            desde_administrar: false,
            resumenes: None,
            indice_actual: 0,
            focos: Focos::default(),
            preparando: false,
            al_abrir_abierto: false,
            foco_nombre: crate::components::foco(cx),
            enfocar: true,
        }
    }
}

// Focos (índices de `Estado::focos`).
const FOCO_PERFIL: usize = 0;
const FOCO_AGREGAR: usize = 60;
const FOCO_ADMINISTRAR: usize = 61;
const FOCO_IR: usize = 130;
const FOCO_OTRO: usize = 131;
const FOCO_COLOR: usize = 140;
const FOCO_ICONO: usize = 150;
const FOCO_ICONO_IMAGEN: usize = 153;
const FOCO_ICONO_QUITAR: usize = 154;
const FOCO_COPIAR: usize = 162;
const FOCO_DE_CERO: usize = 163;
const FOCO_GUARDAR: usize = 164;
const FOCO_CANCELAR: usize = 165;
const FOCO_ADMIN_NUEVO: usize = 170;
const FOCO_ADMIN_INVITADO: usize = 171;
const FOCO_ADMIN_LISTO: usize = 172;
const FOCO_ADMIN_FILA: usize = 200;

// ---------------------------------------------------------------------------
// Abrir, cerrar y moverse
// ---------------------------------------------------------------------------

/// Abre «¿Quién juega?» en `vista`.
pub fn abrir(shell: &mut AppShell, vista: Vista, cx: &mut Context<AppShell>) {
    shell.menu_perfil = false;
    shell.quien_juega = Some(Estado::new(vista, cx));
    cx.notify();
}

/// Al arrancar: «¿Quién juega?» si hay más de un perfil, salvo que en «Al abrir» se haya
/// elegido entrar directo o se haya abierto con `--profile`.
pub fn al_arrancar(s: &chiaki_settings::Settings) -> Option<Vista> {
    (perfiles::AlAbrir::de(s) == perfiles::AlAbrir::Preguntar
        && !perfiles::pedido()
        && perfiles::lista(s).len() > 1)
        .then_some(Vista::Elegir)
}

/// El estado para abrir en `vista` al arrancar (ver [`al_arrancar`]).
pub fn al_arrancar_en(vista: Vista, cx: &mut Context<AppShell>) -> Estado {
    Estado::new(vista, cx)
}

/// «¿Juega alguien más en casa?» (Ajustes › Cuentas): directo a «Nuevo perfil».
pub fn nuevo_perfil(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    abrir(shell, Vista::Elegir, cx);
    nuevo(shell, false, cx);
}

/// Desde el menú del botón de perfil: entra a `p`.
pub fn desde_menu(shell: &mut AppShell, p: &Perfil, cx: &mut Context<AppShell>) {
    abrir(shell, Vista::Elegir, cx);
    elegir(shell, p, cx);
}

fn ir(shell: &mut AppShell, vista: Vista, cx: &mut Context<AppShell>) {
    if let Some(e) = shell.quien_juega.as_mut() {
        e.vista = vista;
        e.error = None;
        e.enfocar = true;
    }
    cx.notify();
}

fn cerrar(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    shell.quien_juega = None;
    // Extra: con el perfil elegido, ¿agregarlo a Steam? (una sola vez).
    crate::pages::settings::steam::ofrecer(shell, cx);
    cx.notify();
}

/// Esc, ○ o «Atrás».
pub fn atras(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    let Some(e) = shell.quien_juega.as_ref() else {
        return;
    };
    match e.vista.clone() {
        Vista::Elegir => cerrar(shell, cx),
        Vista::Hola { listo: true, .. } => cerrar(shell, cx),
        Vista::Hola { listo: false, .. } => {}
        Vista::Formulario => {
            // Cancelado: fuera la imagen que se eligió y no se guardó.
            let vuelve = if e.desde_administrar {
                Vista::Administrar
            } else {
                Vista::Elegir
            };
            perfiles::limpiar_avatares(
                &shell
                    .backend
                    .settings()
                    .lock()
                    .unwrap_or_else(|p| p.into_inner()),
            );
            ir(shell, vuelve, cx)
        }
        Vista::Administrar => ir(shell, Vista::Elegir, cx),
    }
}

/// Elegir un perfil en la cuadrícula (o en el menú).
fn elegir(shell: &mut AppShell, p: &Perfil, cx: &mut Context<AppShell>) {
    entrar(shell, &p.nombre, cx);
}

/// Entra a `nombre`: si ya está abierto, solo saluda; si no, lo abre (el «Hola» espera).
fn entrar(shell: &mut AppShell, nombre: &str, cx: &mut Context<AppShell>) {
    let listo = nombre == perfiles::actual();
    ir(
        shell,
        Vista::Hola {
            nombre: nombre.to_owned(),
            listo,
        },
        cx,
    );
    if !listo {
        perfiles::cambiar_a(shell, nombre, perfiles::Despues::Hola, cx);
    }
}

/// Ya se abrió el perfil (lo llama `perfiles` al terminar de cambiar).
pub(crate) fn abierto(shell: &mut AppShell, nombre: &str) -> bool {
    match shell.quien_juega.as_mut() {
        Some(e) if matches!(&e.vista, Vista::Hola { nombre: n, .. } if n == nombre) => {
            e.vista = Vista::Hola {
                nombre: nombre.to_owned(),
                listo: true,
            };
            e.enfocar = true;
            true
        }
        _ => false,
    }
}

/// No se pudo abrir: de vuelta a elegir (el aviso lo da `perfiles`).
pub(crate) fn no_se_abrio(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    if shell
        .quien_juega
        .as_ref()
        .is_some_and(|e| matches!(e.vista, Vista::Hola { listo: false, .. }))
    {
        ir(shell, Vista::Elegir, cx);
    }
}

// ---------------------------------------------------------------------------
// Crear, editar y borrar
// ---------------------------------------------------------------------------

/// «Agregar perfil»: el formulario vacío.
fn nuevo(shell: &mut AppShell, desde_administrar: bool, cx: &mut Context<AppShell>) {
    let usados: Vec<&'static str> = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        perfiles::lista(&s).iter().map(|p| p.color).collect()
    };
    // El primer color que nadie tiene (si ya están todos, el primero).
    let color = mascota::PELAJES
        .iter()
        .map(|p| p.id)
        .find(|c| !usados.contains(c))
        .unwrap_or(mascota::PELAJES[0].id);
    if let Some(e) = shell.quien_juega.as_mut() {
        e.borrador = Borrador {
            color,
            copiar: true,
            ..Borrador::default()
        };
        e.desde_administrar = desde_administrar;
    }
    ir(shell, Vista::Formulario, cx);
}

/// «Editar»: el formulario con lo de `nombre`.
fn editar(shell: &mut AppShell, nombre: &str, cx: &mut Context<AppShell>) {
    let p = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        perfiles::lista(&s).into_iter().find(|p| p.nombre == nombre)
    };
    let Some(p) = p else { return };
    if let Some(e) = shell.quien_juega.as_mut() {
        e.borrador = Borrador {
            editando: Some(p.nombre.clone()),
            nombre: p.visible.clone(),
            color: p.color,
            invitado: p.invitado,
            // Una imagen que ya no está: el de siempre (así se ve cuál queda).
            icono: match p.icono.imagen() {
                Some(n) if crate::avatares::ruta(n).is_none() => Icono::default(),
                _ => p.icono.clone(),
            },
            ..Borrador::default()
        };
        e.desde_administrar = true;
    }
    ir(shell, Vista::Formulario, cx);
}

/// «Crear» o «Guardar».
fn guardar(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    let Some(e) = shell.quien_juega.as_ref() else {
        return;
    };
    let b = e.borrador.clone();
    let lista = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        perfiles::lista(&s)
    };
    let nombre = match perfiles::validar_nombre(&b.nombre, b.editando.as_deref(), &lista) {
        Ok(n) => n,
        Err(error) => {
            if let Some(e) = shell.quien_juega.as_mut() {
                e.error = Some(error);
                e.enfocar = true;
            }
            cx.notify();
            return;
        }
    };
    match b.editando.clone() {
        None => match perfiles::crear(shell, &nombre, &b) {
            Ok(()) => {
                tracing::info!("profiles: profile created");
                ir(
                    shell,
                    Vista::Hola {
                        nombre: nombre.clone(),
                        listo: false,
                    },
                    cx,
                );
                // Después, a vincular sus cuentas (el invitado no tiene).
                let despues = if b.invitado {
                    perfiles::Despues::Hola
                } else {
                    perfiles::Despues::Vincular
                };
                perfiles::cambiar_a(shell, &nombre, despues, cx);
            }
            Err(error) => fallo_al_guardar(shell, error, cx),
        },
        Some(editando) => match perfiles::editar(shell, &editando, &nombre, &b) {
            Ok(()) => {
                ir(shell, Vista::Administrar, cx);
                shell.push_toast(
                    crate::components::ToastData::new(
                        crate::components::ToastKind::Success,
                        t!("perfiles.guardado"),
                    ),
                    cx,
                );
            }
            Err(error) => fallo_al_guardar(shell, error, cx),
        },
    }
}

fn fallo_al_guardar(shell: &mut AppShell, error: String, cx: &mut Context<AppShell>) {
    tracing::warn!("profiles: could not save the profile: {error}");
    shell.push_toast(
        crate::components::ToastData::new(
            crate::components::ToastKind::Danger,
            t!("perfiles.no_se_guardo"),
        )
        .message(error),
        cx,
    );
}

/// «Agregar invitado»: un perfil sin cuentas, solo para la capturadora y los clips.
fn nuevo_invitado(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    let lista = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        perfiles::lista(&s)
    };
    // «Invitado», o «Invitado 2»… si ya hay uno con ese nombre.
    let base = t!("perfiles.invitado");
    let nombre = (1..)
        .map(|i| {
            if i == 1 {
                base.to_owned()
            } else {
                format!("{base} {i}")
            }
        })
        .find(|n| perfiles::validar_nombre(n, None, &lista).is_ok())
        .unwrap_or_else(|| base.to_owned());
    let b = Borrador {
        nombre: nombre.clone(),
        color: "blanco",
        invitado: true,
        ..Borrador::default()
    };
    match perfiles::crear(shell, &nombre, &b) {
        Ok(()) => {
            tracing::info!("profiles: guest profile created");
            cx.notify();
        }
        Err(error) => fallo_al_guardar(shell, error, cx),
    }
}

/// «Borrar»: primero se confirma.
fn confirmar_borrar(shell: &mut AppShell, nombre: &str, cx: &mut Context<AppShell>) {
    let visible = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        perfiles::lista(&s)
            .into_iter()
            .find(|p| p.nombre == nombre)
            .map(|p| p.visible)
    };
    let Some(visible) = visible else { return };
    let weak = cx.entity().downgrade();
    let nombre = nombre.to_owned();
    let dialogo = Dialog::new(
        "perfil-borrar",
        t!("perfiles.borrar_titulo", nombre = visible),
        t!("perfiles.borrar_desc"),
    )
    .button(DialogButton::new(t!("common.cancel"), ButtonVariant::Ghost))
    .button(
        DialogButton::new(t!("perfiles.borrar"), ButtonVariant::Danger).action(move |_, cx| {
            let nombre = nombre.clone();
            let _ = weak.update(cx, |shell, cx| perfiles::borrar(shell, &nombre, cx));
        }),
    );
    shell.push_dialog(dialogo, cx);
}

fn pedir_borrar(shell: &mut AppShell, p: &Perfil, cx: &mut Context<AppShell>) {
    confirmar_borrar(shell, &p.nombre, cx);
}

fn pedir_editar(shell: &mut AppShell, p: &Perfil, cx: &mut Context<AppShell>) {
    editar(shell, &p.nombre, cx);
}

// ---------------------------------------------------------------------------
// Dibujo
// ---------------------------------------------------------------------------

fn texto(s: impl Into<SharedString>) -> gpui::Div {
    div().child(s.into())
}

fn titulo(s: impl Into<SharedString>) -> gpui::Div {
    texto(s)
        .text_size(px(theme::SIZE_DISPLAY))
        .font_family(theme::FONT_DISPLAY)
        .font_weight(FontWeight(theme::WEIGHT_DISPLAY))
        .text_color(theme::text_primary())
}

fn secundario(s: impl Into<SharedString>) -> gpui::Div {
    texto(s)
        .text_size(px(theme::SIZE_BODY))
        .text_color(theme::text_secondary())
}

fn etiqueta(s: impl Into<SharedString>, color: gpui::Hsla) -> gpui::Div {
    div()
        .px(px(8.0))
        .py(px(2.0))
        .rounded_full()
        .bg(theme::surface2())
        .text_size(px(theme::SIZE_CAPTION))
        .font_weight(FontWeight(theme::WEIGHT_CAPTION))
        .text_color(color)
        .child(s.into())
}

/// Lo que tiene cada perfil, para las etiquetas de su tarjeta.
fn etiquetas(p: &Perfil, resumen: Option<&perfiles::Resumen>, xbox: bool) -> Vec<AnyElement> {
    let mut v = Vec::new();
    if p.invitado {
        v.push(
            etiqueta(t!("perfiles.solo_capturadora"), theme::text_secondary()).into_any_element(),
        );
        return v;
    }
    let ps = resumen.is_some_and(|r| r.playstation);
    // Con consolas, ya se ven debajo (con su nombre).
    let con_consolas = resumen.is_some_and(|r| !r.consolas.is_empty());
    if ps && !con_consolas {
        v.push(etiqueta("PlayStation", theme::text_secondary()).into_any_element());
    }
    if xbox {
        v.push(etiqueta("Xbox", theme::text_secondary()).into_any_element());
    }
    if !ps && !xbox {
        v.push(etiqueta(t!("perfiles.sin_vincular"), theme::text_disabled()).into_any_element());
    }
    v
}

/// Las consolas del perfil (ícono, nombre y modelo), como mucho `max`; las demás, «y N más».
/// La capturadora no sale (ver [`perfiles::consolas_de_perfil`]).
fn lista_consolas(r: Option<&perfiles::Resumen>, max: usize, centrar: bool) -> Option<AnyElement> {
    let consolas = &r?.consolas;
    if consolas.is_empty() {
        return None;
    }
    let mut col = div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .max_w_full()
        .when(centrar, |el| el.items_center());
    for c in consolas.iter().take(max) {
        col = col.child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .max_w_full()
                .text_size(px(theme::SIZE_CAPTION))
                .child(crate::consola::icono_consola(
                    c.tipo,
                    14.0,
                    theme::accent_soft(),
                ))
                .child(
                    texto(c.nombre.clone())
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_color(theme::text_secondary()),
                )
                // El dibujo solo no dice qué modelo es.
                .when(c.nombre != c.tipo.nombre(), |el| {
                    el.child(
                        texto(c.tipo.nombre())
                            .flex_none()
                            .text_color(theme::text_disabled()),
                    )
                }),
        );
    }
    if consolas.len() > max {
        col = col.child(
            texto(t!("perfiles.consolas_mas", n = consolas.len() - max))
                .text_size(px(theme::SIZE_CAPTION))
                .text_color(theme::text_disabled()),
        );
    }
    Some(col.into_any_element())
}

/// Todo «¿Quién juega?», encima de la ventana.
pub fn capa(shell: &mut AppShell, window: &mut Window, cx: &mut Context<AppShell>) -> AnyElement {
    let Some(vista) = shell.quien_juega.as_ref().map(|e| e.vista.clone()) else {
        return div().into_any_element();
    };
    let cuerpo = match &vista {
        Vista::Elegir => vista_elegir(shell, cx),
        Vista::Hola { nombre, listo } => vista_hola(shell, nombre, *listo, cx),
        Vista::Formulario => vista_formulario(shell, cx),
        Vista::Administrar => vista_administrar(shell, cx),
    };
    if let Some(e) = shell.quien_juega.as_mut() {
        if std::mem::take(&mut e.enfocar) {
            let foco = foco_inicial(e, cx);
            window.defer(cx, move |window, _| foco.focus(window));
        }
    }
    div()
        .id("quien-juega")
        .absolute()
        .inset_0()
        .occlude()
        .bg(theme::bg())
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .items_center()
        .child(
            // Arriba a la izquierda, el ajolote y «Axolot», como en la barra.
            div()
                .w_full()
                .flex()
                .items_center()
                .gap_2()
                .px(px(theme::SP_6))
                .pt(px(theme::SP_5))
                .child(mascota::imagen(Pose::Cabeza, 36.0, 24.0))
                .child(
                    texto("Axolot")
                        .font_weight(FontWeight(theme::WEIGHT_TITLE))
                        .text_color(theme::text_primary()),
                ),
        )
        .child(
            div()
                .w_full()
                .max_w(px(980.0))
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(theme::SP_5))
                .px(px(theme::SP_6))
                .py(px(theme::SP_6))
                .child(cuerpo),
        )
        .into_any_element()
}

fn foco_inicial(e: &mut Estado, cx: &mut Context<AppShell>) -> FocusHandle {
    match &e.vista {
        Vista::Elegir => {
            let i = e.indice_actual;
            e.focos.de(FOCO_PERFIL + i, cx)
        }
        Vista::Hola { listo: true, .. } => e.focos.de(FOCO_IR, cx),
        Vista::Hola { listo: false, .. } => e.focos.de(FOCO_OTRO, cx),
        Vista::Formulario => e.foco_nombre.clone(),
        Vista::Administrar => e.focos.de(FOCO_ADMIN_FILA, cx),
    }
}

/// La cuadrícula de perfiles.
fn vista_elegir(shell: &mut AppShell, cx: &mut Context<AppShell>) -> AnyElement {
    let (lista, al_abrir, opciones_al_abrir) = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        (perfiles::lista(&s), perfiles::AlAbrir::de(&s), perfiles::AlAbrir::opciones(&s))
    };
    let actual = perfiles::actual();
    let xbox = crate::pages::settings::xbox::conectado();
    let weak = cx.entity().downgrade();
    let Some(e) = shell.quien_juega.as_mut() else {
        return div().into_any_element();
    };
    if e.resumenes.is_none() {
        e.resumenes = Some(perfiles::resumenes(&lista));
    }
    e.indice_actual = lista.iter().position(|p| p.nombre == actual).unwrap_or(0);
    let resumenes = e.resumenes.clone().unwrap_or_default();

    let mut tarjetas: Vec<AnyElement> = Vec::new();
    for (i, p) in lista.iter().enumerate() {
        let foco = e.focos.de(FOCO_PERFIL + i, cx);
        let resumen = resumenes
            .iter()
            .find(|(n, _)| *n == p.nombre)
            .map(|(_, r)| r);
        let p2 = p.clone();
        tarjetas.push(
            div()
                .id(("quien-perfil", i))
                .track_focus(&foco)
                .cursor_pointer()
                .w(px(190.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(14.0))
                .px(px(10.0))
                .py(px(18.0))
                .rounded(px(22.0))
                .border_2()
                .border_color(gpui::transparent_black())
                .hover(|s| s.bg(theme::surface()))
                .focus(|s| s.bg(theme::surface()).border_color(theme::accent()))
                .on_click(cx.listener(move |shell, _, _, cx| elegir(shell, &p2, cx)))
                .child(avatar(p, 150.0))
                .child(
                    div().flex().items_center().gap_1().max_w_full().child(
                        texto(p.visible.clone())
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_size(px(theme::SIZE_TITLE))
                            .font_weight(FontWeight(theme::WEIGHT_TITLE))
                            .text_color(theme::text_primary()),
                    ),
                )
                .when(p.nombre == actual, |el| {
                    el.child(
                        texto(t!("perfiles.abierto"))
                            .text_size(px(theme::SIZE_CAPTION))
                            .text_color(theme::accent_soft()),
                    )
                })
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_center()
                        .gap_1()
                        .children(etiquetas(p, resumen, xbox)),
                )
                .when(!p.invitado, |el| {
                    el.children(lista_consolas(resumen, 3, true))
                })
                .into_any_element(),
        );
    }
    let foco_agregar = e.focos.de(FOCO_AGREGAR, cx);
    tarjetas.push(
        div()
            .id("quien-agregar")
            .track_focus(&foco_agregar)
            .cursor_pointer()
            .w(px(190.0))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(14.0))
            .px(px(10.0))
            .py(px(18.0))
            .rounded(px(22.0))
            .border_2()
            .border_color(gpui::transparent_black())
            .hover(|s| s.bg(theme::surface()))
            .focus(|s| s.bg(theme::surface()).border_color(theme::accent()))
            .on_click(cx.listener(|shell, _, _, cx| nuevo(shell, false, cx)))
            .child(
                div()
                    .size(px(150.0))
                    .rounded_full()
                    .border(px(3.0))
                    .border_dashed()
                    .border_color(theme::outline())
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icons::icon(
                        icons::paths::PLUS,
                        40.0,
                        theme::text_secondary(),
                    )),
            )
            .child(
                texto(t!("perfiles.agregar"))
                    .text_size(px(theme::SIZE_TITLE))
                    .font_weight(FontWeight(theme::WEIGHT_TITLE))
                    .text_color(theme::text_secondary()),
            )
            .into_any_element(),
    );

    let foco_admin = e.focos.de(FOCO_ADMINISTRAR, cx);
    let al_abrir_abierto = e.al_abrir_abierto;
    let weak_abrir = weak.clone();
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(theme::SP_6))
        .child(titulo(t!("perfiles.quien_juega")).text_size(px(44.0)))
        .child(
            div()
                .flex()
                .flex_wrap()
                .justify_center()
                .gap(px(theme::SP_4))
                .children(tarjetas),
        )
        .child(
            Button::new("quien-administrar", t!("barra.administrar_perfiles"))
                .variant(ButtonVariant::Ghost)
                .focus_handle(foco_admin)
                .on_click(cx.listener(|shell, _, _, cx| ir(shell, Vista::Administrar, cx))),
        )
        // «Al abrir»: preguntar, el último o siempre uno (como elegir la cuenta al abrir).
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(theme::SP_3))
                .child(texto(t!("perfiles.al_abrir")).text_color(theme::text_primary()))
                .child(
                    Select::new("quien-al-abrir")
                        .options(opciones_al_abrir)
                        .selected(al_abrir.valor())
                        .open(al_abrir_abierto)
                        .width(280.0)
                        .on_open_change(move |abierto, _, cx| {
                            let _ = weak_abrir.update(cx, |shell, cx| {
                                if let Some(e) = shell.quien_juega.as_mut() {
                                    e.al_abrir_abierto = abierto;
                                }
                                cx.notify();
                            });
                        })
                        .on_select(move |v, _, cx| {
                            let v = v.to_string();
                            let _ = weak.update(cx, |shell, cx| fijar_al_abrir(shell, &v, cx));
                        }),
                ),
        )
        .child(
            secundario(t!("perfiles.que_es_de_cada_uno"))
                .max_w(px(560.0))
                .text_center(),
        )
        .into_any_element()
}

fn fijar_al_abrir(shell: &mut AppShell, valor: &str, cx: &mut Context<AppShell>) {
    if let Some(e) = shell.quien_juega.as_mut() {
        e.al_abrir_abierto = false;
    }
    let r = shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .update(|s| perfiles::fijar_al_abrir(s, valor));
    if let Err(e) = r {
        tracing::warn!("profiles: could not save the on-start profile setting: {e}");
    }
    cx.notify();
}

fn perfil_de(shell: &AppShell, nombre: &str) -> Option<Perfil> {
    let s = shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    perfiles::lista(&s).into_iter().find(|p| p.nombre == nombre)
}

/// «Hola, X».
fn vista_hola(
    shell: &mut AppShell,
    nombre: &str,
    listo: bool,
    cx: &mut Context<AppShell>,
) -> AnyElement {
    let p = perfil_de(shell, nombre).unwrap_or_else(|| Perfil {
        nombre: nombre.to_owned(),
        visible: nombre.to_owned(),
        color: perfiles::color_por_nombre(nombre),
        invitado: false,
        icono: perfiles::Icono::default(),
    });
    let Some(e) = shell.quien_juega.as_mut() else {
        return div().into_any_element();
    };
    let foco_ir = e.focos.de(FOCO_IR, cx);
    let foco_otro = e.focos.de(FOCO_OTRO, cx);
    let estado = if !listo {
        t!("perfiles.cargando")
    } else if p.invitado {
        t!("perfiles.invitado_desc")
    } else {
        t!("perfiles.listo")
    };
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(theme::SP_4))
        .child(avatar(&p, 170.0))
        .child(titulo(t!("perfiles.hola", nombre = p.visible)).text_size(px(40.0)))
        .child(secundario(estado).text_center())
        .child(
            div()
                .flex()
                .gap(px(theme::SP_3))
                .pt(px(theme::SP_3))
                .child(
                    Button::new("quien-ir", t!("perfiles.ir_a_inicio"))
                        .variant(ButtonVariant::Primary)
                        .disabled(!listo)
                        .focus_handle(foco_ir)
                        .on_click(cx.listener(|shell, _, _, cx| cerrar(shell, cx))),
                )
                .child(
                    Button::new("quien-otro", t!("perfiles.elegir_otro"))
                        .variant(ButtonVariant::Ghost)
                        .disabled(!listo)
                        .focus_handle(foco_otro)
                        .on_click(cx.listener(|shell, _, _, cx| ir(shell, Vista::Elegir, cx))),
                ),
        )
        .into_any_element()
}

/// Un título pequeño de sección del formulario, con su explicación debajo.
fn rotulo(s: &'static str, desc: Option<&'static str>) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(
            texto(s)
                .font_weight(FontWeight(theme::WEIGHT_HEADLINE))
                .text_color(theme::text_primary()),
        )
        .when_some(desc, |el, d| {
            el.child(secundario(d).text_size(px(theme::SIZE_CAPTION)))
        })
}

/// Una opción de «Empezar con».
fn opcion(
    id: &'static str,
    s: impl Into<SharedString>,
    elegida: bool,
    foco: FocusHandle,
    copiar: bool,
    cx: &mut Context<AppShell>,
) -> AnyElement {
    div()
        .id(id)
        .track_focus(&foco)
        .cursor_pointer()
        .px(px(theme::SP_4))
        .py(px(theme::SP_2))
        .rounded(px(theme::RADIUS_MD))
        .bg(theme::surface2())
        .border_2()
        .border_color(if elegida {
            theme::accent()
        } else {
            gpui::transparent_black()
        })
        .text_color(if elegida {
            theme::text_primary()
        } else {
            theme::text_secondary()
        })
        .font_weight(FontWeight(if elegida {
            theme::WEIGHT_HEADLINE
        } else {
            theme::WEIGHT_BODY
        }))
        .hover(|s| s.border_color(theme::accent_soft()))
        .focus(|s| s.border_color(theme::accent()))
        .on_click(cx.listener(move |shell, _, _, cx| {
            if let Some(e) = shell.quien_juega.as_mut() {
                e.borrador.copiar = copiar;
            }
            cx.notify();
        }))
        .child(s.into())
        .into_any_element()
}

/// Los colores del ajolote para elegir.
fn colores(e: &mut Estado, cx: &mut Context<AppShell>) -> AnyElement {
    let elegido_id = e.borrador.color;
    let mut muestras: Vec<AnyElement> = Vec::new();
    for (i, pelaje) in mascota::PELAJES.iter().enumerate() {
        let foco = e.focos.de(FOCO_COLOR + i, cx);
        let elegido = pelaje.id == elegido_id;
        let id = pelaje.id;
        // El aro es del color del ajolote (como en el avatar).
        let aro: gpui::Hsla = if elegido {
            gpui::rgb(pelaje.halo).into()
        } else {
            gpui::transparent_black()
        };
        muestras.push(
            div()
                .id(("quien-color", i))
                .track_focus(&foco)
                .cursor_pointer()
                .flex()
                .flex_col()
                .items_center()
                .gap_1()
                .p(px(4.0))
                .rounded(px(theme::RADIUS_MD))
                .border_2()
                .border_color(gpui::transparent_black())
                .focus(|s| s.border_color(theme::accent()))
                .on_click(cx.listener(move |shell, _, _, cx| {
                    if let Some(e) = shell.quien_juega.as_mut() {
                        e.borrador.color = id;
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .size(px(56.0))
                        .rounded_full()
                        .bg(theme::surface2())
                        .border_3()
                        .border_color(aro)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(mascota::imagen_con(
                            Pose::Cabeza,
                            mascota::tema_actual(),
                            pelaje,
                            40.0,
                            40.0,
                        )),
                )
                .child(
                    texto(chiaki_i18n::t(pelaje.nombre))
                        .text_size(px(theme::SIZE_CAPTION))
                        .text_color(if elegido {
                            theme::text_primary()
                        } else {
                            theme::text_secondary()
                        }),
                )
                .into_any_element(),
        );
    }
    div()
        .flex()
        .flex_wrap()
        .gap(px(theme::SP_3))
        .children(muestras)
        .into_any_element()
}

/// Una muestra para elegir (un círculo con su dibujo y el nombre abajo).
fn muestra(
    id: (&'static str, usize),
    foco: &FocusHandle,
    elegida: bool,
    aro: gpui::Hsla,
    dibujo: AnyElement,
    nombre: impl Into<SharedString>,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .track_focus(foco)
        .cursor_pointer()
        .flex()
        .flex_col()
        .items_center()
        .gap_1()
        .p(px(4.0))
        .rounded(px(theme::RADIUS_MD))
        .border_2()
        .border_color(gpui::transparent_black())
        .focus(|s| s.border_color(theme::accent()))
        .child(
            div()
                .size(px(56.0))
                .rounded_full()
                .overflow_hidden()
                .bg(theme::surface2())
                .border_3()
                .border_color(if elegida {
                    aro
                } else {
                    gpui::transparent_black()
                })
                .flex()
                .items_center()
                .justify_center()
                .child(dibujo),
        )
        .child(
            texto(nombre)
                .max_w(px(88.0))
                .text_size(px(theme::SIZE_CAPTION))
                .text_color(if elegida {
                    theme::text_primary()
                } else {
                    theme::text_secondary()
                }),
        )
}

/// El ícono: el ajolote (con gorrito, sin gorrito o entero con el mando, del color elegido) o
/// una imagen propia.
fn iconos(e: &mut Estado, cx: &mut Context<AppShell>) -> AnyElement {
    let pelaje = mascota::buscar(e.borrador.color);
    let tema = mascota::tema_actual();
    let aro: gpui::Hsla = gpui::rgb(pelaje.halo).into();
    let icono = e.borrador.icono.clone();
    let preparando = e.preparando;
    let mut muestras: Vec<AnyElement> = Vec::new();
    for (i, pose) in Icono::AJOLOTES.into_iter().enumerate() {
        let foco = e.focos.de(FOCO_ICONO + i, cx);
        let lado = if pose == Pose::Cuerpo { 44.0 } else { 40.0 };
        muestras.push(
            muestra(
                ("quien-icono", i),
                &foco,
                icono == Icono::Ajolote(pose),
                aro,
                mascota::imagen_con(pose, tema, pelaje, lado, lado).into_any_element(),
                Icono::nombre_de(pose),
            )
            .on_click(cx.listener(move |shell, _, _, cx| {
                if let Some(e) = shell.quien_juega.as_mut() {
                    e.borrador.icono = Icono::Ajolote(pose);
                }
                cx.notify();
            }))
            .into_any_element(),
        );
    }
    // «Tu imagen…»: la elegida (si sigue ahí) o el ícono de elegir un archivo.
    let foco_imagen = e.focos.de(FOCO_ICONO_IMAGEN, cx);
    let ruta = icono.imagen().and_then(crate::avatares::ruta);
    let sin_imagen =
        || icons::icon(icons::paths::FOLDER, 22.0, theme::text_secondary()).into_any_element();
    let dibujo = match ruta.clone() {
        Some(r) => gpui::img(r)
            .size(px(50.0))
            .rounded_full()
            .object_fit(gpui::ObjectFit::Cover)
            .with_fallback(sin_imagen)
            .into_any_element(),
        None => sin_imagen(),
    };
    let nombre = if preparando {
        t!("perfiles.icono_preparando")
    } else if ruta.is_some() {
        t!("perfiles.icono_cambiar_imagen")
    } else {
        t!("perfiles.icono_imagen")
    };
    muestras.push(
        muestra(
            ("quien-icono", Icono::AJOLOTES.len()),
            &foco_imagen,
            ruta.is_some(),
            aro,
            dibujo,
            nombre,
        )
        .on_click(cx.listener(|shell, _, _, cx| elegir_imagen(shell, cx)))
        .into_any_element(),
    );
    let foco_quitar = e.focos.de(FOCO_ICONO_QUITAR, cx);
    div()
        .flex()
        .flex_col()
        .gap(px(theme::SP_2))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(theme::SP_3))
                .children(muestras),
        )
        .when(ruta.is_some(), |el| {
            el.child(
                div().flex().child(
                    Button::new("quien-icono-quitar", t!("perfiles.icono_quitar"))
                        .variant(ButtonVariant::Ghost)
                        .focus_handle(foco_quitar)
                        .on_click(cx.listener(|shell, _, _, cx| {
                            if let Some(e) = shell.quien_juega.as_mut() {
                                e.borrador.icono = Icono::default();
                            }
                            cx.notify();
                        })),
                ),
            )
        })
        .into_any_element()
}

/// «Tu imagen…»: elegir una PNG, JPG o WebP; se recorta y se guarda la copia en segundo plano.
fn elegir_imagen(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    if shell.quien_juega.as_ref().is_none_or(|e| e.preparando) {
        return;
    }
    let rx = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some(t!("perfiles.icono_elegir").into()),
    });
    cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
        let Ok(Ok(Some(mut rutas))) = rx.await else {
            return;
        };
        let Some(origen) = rutas.pop() else {
            return;
        };
        let _ = this.update(cx, |shell, cx| {
            if let Some(e) = shell.quien_juega.as_mut() {
                e.preparando = true;
            }
            cx.notify();
        });
        let hecho = cx
            .background_executor()
            .spawn(async move { crate::avatares::guardar(&origen) })
            .await;
        let _ = this.update(cx, |shell, cx| {
            let en_formulario = shell
                .quien_juega
                .as_ref()
                .is_some_and(|e| e.vista == Vista::Formulario);
            if let Some(e) = shell.quien_juega.as_mut() {
                e.preparando = false;
            }
            match hecho {
                // Si ya se cerró el formulario, la copia no la usa nadie: se borra la próxima
                // vez que se limpie.
                Ok(nombre) => {
                    if en_formulario {
                        if let Some(e) = shell.quien_juega.as_mut() {
                            e.borrador.icono = Icono::Imagen(nombre);
                        }
                    }
                }
                Err(error) => {
                    tracing::warn!("profiles: the chosen icon image can't be used ({error})");
                    shell.push_toast(
                        crate::components::ToastData::new(
                            crate::components::ToastKind::Danger,
                            t!("perfiles.icono_no_se_pudo"),
                        )
                        .message(error.texto()),
                        cx,
                    );
                }
            }
            cx.notify();
        });
    })
    .detach();
}

/// «Nuevo perfil» y «Editar perfil».
fn vista_formulario(shell: &mut AppShell, cx: &mut Context<AppShell>) -> AnyElement {
    let actual_visible = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        perfiles::perfil_actual(&s).visible
    };
    let weak = cx.entity().downgrade();
    let Some(e) = shell.quien_juega.as_mut() else {
        return div().into_any_element();
    };
    let b = e.borrador.clone();
    let nuevo = b.editando.is_none();
    let vista_previa = Perfil {
        nombre: String::new(),
        visible: b.nombre.clone(),
        color: b.color,
        invitado: b.invitado,
        icono: b.icono.clone(),
    };
    let muestras = colores(e, cx);
    let selector_icono = iconos(e, cx);
    let foco_copiar = e.focos.de(FOCO_COPIAR, cx);
    let foco_de_cero = e.focos.de(FOCO_DE_CERO, cx);
    let foco_guardar = e.focos.de(FOCO_GUARDAR, cx);
    let foco_cancelar = e.focos.de(FOCO_CANCELAR, cx);
    let foco_nombre = e.foco_nombre.clone();
    let error = e.error;

    let mut tarjeta = div()
        .w_full()
        .max_w(px(600.0))
        .flex()
        .flex_col()
        .gap(px(theme::SP_5))
        .p(px(theme::SP_5))
        .rounded(px(theme::RADIUS_LG))
        .bg(theme::surface())
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(theme::SP_2))
                .child(rotulo(t!("perfiles.nombre"), None))
                .child(
                    TextField::new("quien-nombre")
                        .value(b.nombre.clone())
                        .placeholder(t!("perfiles.nombre_ejemplo"))
                        .width(360.0)
                        .focus_handle(foco_nombre)
                        .on_change(move |v, _, cx| {
                            let v = v.to_string();
                            let _ = weak.update(cx, |shell, cx| {
                                if let Some(e) = shell.quien_juega.as_mut() {
                                    e.borrador.nombre = v;
                                    e.error = None;
                                }
                                cx.notify();
                            });
                        }),
                )
                .when_some(error, |el, error| {
                    el.child(
                        texto(error)
                            .text_size(px(theme::SIZE_BODY))
                            .text_color(theme::danger()),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(theme::SP_2))
                .child(rotulo(t!("perfiles.color"), None))
                .child(muestras),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(theme::SP_2))
                .child(rotulo(
                    t!("perfiles.icono"),
                    Some(t!("perfiles.icono_desc")),
                ))
                .child(selector_icono),
        );

    if nuevo && !b.invitado {
        tarjeta = tarjeta
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme::SP_2))
                    .child(rotulo(
                        t!("perfiles.empezar_con"),
                        Some(t!("perfiles.empezar_con_desc")),
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(theme::SP_2))
                            .child(opcion(
                                "quien-copiar",
                                t!("perfiles.ajustes_de", nombre = actual_visible),
                                b.copiar,
                                foco_copiar,
                                true,
                                cx,
                            ))
                            .child(opcion(
                                "quien-de-cero",
                                t!("perfiles.de_cero"),
                                !b.copiar,
                                foco_de_cero,
                                false,
                                cx,
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(theme::SP_2))
                    .p(px(theme::SP_3))
                    .rounded(px(theme::RADIUS_MD))
                    .bg(theme::surface2())
                    .child(icons::icon(icons::paths::INFO, 16.0, theme::info()))
                    .child(
                        secundario(t!("perfiles.nota_vincular"))
                            .flex_1()
                            .text_size(px(theme::SIZE_CAPTION)),
                    ),
            );
    }

    let guardar_texto = if !nuevo {
        t!("perfiles.guardar")
    } else if b.invitado {
        t!("perfiles.crear")
    } else {
        t!("perfiles.crear_y_vincular")
    };
    tarjeta = tarjeta.child(
        div()
            .flex()
            .justify_end()
            .gap(px(theme::SP_3))
            .child(
                Button::new("quien-cancelar", t!("common.cancel"))
                    .variant(ButtonVariant::Ghost)
                    .focus_handle(foco_cancelar)
                    .on_click(cx.listener(|shell, _, _, cx| atras(shell, cx))),
            )
            .child(
                Button::new("quien-guardar", guardar_texto)
                    .variant(ButtonVariant::Primary)
                    .focus_handle(foco_guardar)
                    .on_click(cx.listener(|shell, _, _, cx| guardar(shell, cx))),
            ),
    );

    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(theme::SP_4))
        .child(avatar(&vista_previa, 120.0))
        .child(titulo(if nuevo {
            t!("perfiles.nuevo_titulo")
        } else {
            t!("perfiles.editar_titulo")
        }))
        .child(tarjeta)
        .into_any_element()
}

/// «Administrar perfiles».
fn vista_administrar(shell: &mut AppShell, cx: &mut Context<AppShell>) -> AnyElement {
    let lista = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        perfiles::lista(&s)
    };
    let actual = perfiles::actual();
    let hay_invitado = lista.iter().any(|p| p.invitado);
    let Some(e) = shell.quien_juega.as_mut() else {
        return div().into_any_element();
    };
    if e.resumenes.is_none() {
        e.resumenes = Some(perfiles::resumenes(&lista));
    }
    let resumenes = e.resumenes.clone().unwrap_or_default();

    let mut filas: Vec<AnyElement> = Vec::new();
    for (i, p) in lista.iter().enumerate() {
        let foco_editar = e.focos.de(FOCO_ADMIN_FILA + 2 * i, cx);
        let foco_borrar = e.focos.de(FOCO_ADMIN_FILA + 2 * i + 1, cx);
        let principal = p.nombre.is_empty();
        let abierto = p.nombre == actual;
        let mut marcas: Vec<AnyElement> = Vec::new();
        if principal {
            marcas.push(
                etiqueta(t!("perfiles.principal"), theme::text_secondary()).into_any_element(),
            );
        }
        if p.invitado {
            marcas.push(
                etiqueta(t!("perfiles.solo_capturadora"), theme::text_secondary())
                    .into_any_element(),
            );
        }
        if abierto {
            marcas.push(etiqueta(t!("perfiles.abierto"), theme::accent_soft()).into_any_element());
        }
        let p_editar = p.clone();
        let p_borrar = p.clone();
        filas.push(
            div()
                .flex()
                .items_center()
                .gap(px(theme::SP_3))
                .py(px(theme::SP_3))
                .when(i > 0, |el| el.border_t_1().border_color(theme::outline()))
                .child(avatar(p, 44.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            texto(p.visible.clone())
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .font_weight(FontWeight(theme::WEIGHT_HEADLINE))
                                .text_color(theme::text_primary()),
                        )
                        .child(div().flex().flex_wrap().gap_1().children(marcas))
                        .children(lista_consolas(
                            resumenes
                                .iter()
                                .find(|(n, _)| *n == p.nombre)
                                .map(|(_, r)| r),
                            4,
                            false,
                        )),
                )
                .child(
                    Button::new(("quien-editar", i), t!("perfiles.editar"))
                        .variant(ButtonVariant::Ghost)
                        .focus_handle(foco_editar)
                        .on_click(
                            cx.listener(move |shell, _, _, cx| pedir_editar(shell, &p_editar, cx)),
                        ),
                )
                .when(!principal, |el| {
                    el.child(
                        Button::new(("quien-borrar", i), t!("perfiles.borrar"))
                            .variant(ButtonVariant::Danger)
                            .disabled(abierto)
                            .focus_handle(foco_borrar)
                            .on_click(cx.listener(move |shell, _, _, cx| {
                                pedir_borrar(shell, &p_borrar, cx)
                            })),
                    )
                })
                .into_any_element(),
        );
    }
    let foco_nuevo = e.focos.de(FOCO_ADMIN_NUEVO, cx);
    let foco_invitado = e.focos.de(FOCO_ADMIN_INVITADO, cx);
    let foco_listo = e.focos.de(FOCO_ADMIN_LISTO, cx);

    div()
        .w_full()
        .max_w(px(680.0))
        .flex()
        .flex_col()
        .gap(px(theme::SP_4))
        .child(titulo(t!("barra.administrar_perfiles")))
        .child(secundario(t!("perfiles.administrar_desc")))
        .child(
            div()
                .flex()
                .flex_col()
                .px(px(theme::SP_4))
                .rounded(px(theme::RADIUS_LG))
                .bg(theme::surface())
                .children(filas),
        )
        .child(secundario(t!("perfiles.borrar_abierto")).text_size(px(theme::SIZE_CAPTION)))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(theme::SP_3))
                .child(
                    Button::new("quien-admin-nuevo", t!("perfiles.agregar"))
                        .variant(ButtonVariant::Ghost)
                        .focus_handle(foco_nuevo)
                        .on_click(cx.listener(|shell, _, _, cx| nuevo(shell, true, cx))),
                )
                .when(!hay_invitado, |el| {
                    el.child(
                        Button::new("quien-admin-invitado", t!("perfiles.agregar_invitado"))
                            .variant(ButtonVariant::Ghost)
                            .focus_handle(foco_invitado)
                            .on_click(cx.listener(|shell, _, _, cx| nuevo_invitado(shell, cx))),
                    )
                })
                .child(div().flex_1())
                .child(
                    Button::new("quien-admin-listo", t!("perfiles.listo_boton"))
                        .variant(ButtonVariant::Primary)
                        .focus_handle(foco_listo)
                        .on_click(cx.listener(|shell, _, _, cx| ir(shell, Vista::Elegir, cx))),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_grupos_de_focos_no_se_pisan() {
        const { assert!(FOCO_PERFIL + 50 < FOCO_AGREGAR) };
        assert!(FOCO_COLOR + mascota::PELAJES.len() <= FOCO_ICONO);
        const { assert!(FOCO_ICONO + Icono::AJOLOTES.len() <= FOCO_ICONO_IMAGEN) };
        const { assert!(FOCO_ICONO_QUITAR < FOCO_COPIAR) };
    }
}
