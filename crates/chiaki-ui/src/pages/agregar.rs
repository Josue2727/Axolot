//! Extra (rediseño): «Agregar consola». El asistente empieza preguntando qué conectas y después
//! pide solo lo que hace falta:
//!
//! * PS5 o PS4: Qué conectas → Tu cuenta → Tu consola → Código → Listo. El protocolo es el de
//!   siempre (`regist_wizard`: el mismo `RegistRequest` y las mismas validaciones); cambian la
//!   presentación y el orden. La versión del sistema de una PS4 sale de lo que la consola
//!   anuncia en la red (`system_version`), así nadie tiene que saberla.
//! * Xbox (en pruebas): Qué conectas → Tu cuenta → Tu consola → Listo, con el mismo inicio de
//!   sesión de Ajustes (`settings::xbox`). No hay código: las consolas salen de la cuenta.
//! * Capturadora HDMI: Qué conectas → Tu consola → Dispositivo → Listo. Extra: «Tu consola»
//!   (PS5, PS4, Xbox, Switch u otra) se guarda por capturadora (ver
//!   [`crate::capturadora::Fuente`]): Inicio y Consolas la muestran con su nombre y el visor da
//!   los consejos que le tocan.
//! * Extra: PS3 (por capturadora): Qué conectas → Conexión → Dispositivo → Listo. Es la
//!   capturadora de siempre, que en Inicio se muestra como «PS3» (ver
//!   [`crate::capturadora::Fuente`]). Por HDMI la PS3 siempre usa HDCP, así que la guía explica
//!   cómo conectarla por componentes o AV (ver `docs/PS3.md`).
//!
//! Se dibuja a pantalla completa mientras `show_regist_wizard` esté puesto. Los nombres de los
//! menús de la consola son los de la ayuda oficial de PlayStation («Cómo cambiar los ajustes de
//! Uso a distancia» y «PS Remote Play en PC y Mac», en cada idioma).

use chiaki_i18n::t;
use chiaki_settings::hosts::Target;
use gpui::{
    div, prelude::FluentBuilder as _, px, AnyElement, App, ClickEvent, Context, FocusHandle,
    FontWeight, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled, Window,
};

use crate::app::AppShell;
use crate::capturadora::Fuente;
use crate::components::{Button, ButtonVariant, StatusKind, TextField};
use crate::consola::TipoConsola;
use crate::dispositivos::{Clase as ClaseDispositivo, Dispositivo, ID_CAPTURA};
use crate::icons;
use crate::pages::home::ConsoleEntry;
use crate::pages::regist_wizard;
use crate::theme;

/// Qué se agrega.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clase {
    Ps5,
    Ps4,
    Xbox,
    Captura,
    /// Extra: una PS3 por la capturadora (componentes o AV).
    Ps3,
}

impl Clase {
    /// Lo que se ofrece en «Qué conectas»: la capturadora y la PS3, que llega por ella, solo
    /// donde hay visor. Al perfil de invitado, solo lo que va por la capturadora: no tiene
    /// cuentas ni consolas vinculadas, y la PS3 por capturadora no necesita ninguna de las dos
    /// (es el mismo visor, con otro nombre en Inicio).
    pub fn ofrecidas(invitado: bool) -> Vec<Clase> {
        let mut v = if invitado {
            Vec::new()
        } else {
            vec![Clase::Ps5, Clase::Ps4, Clase::Xbox]
        };
        if cfg!(any(windows, target_os = "linux")) {
            v.extend([Clase::Ps3, Clase::Captura]);
        }
        v
    }

    pub fn nombre(self) -> &'static str {
        match self {
            Clase::Ps5 => "PS5",
            Clase::Ps4 => "PS4",
            Clase::Xbox => "Xbox",
            Clase::Captura => t!("inicio.capturadora"),
            Clase::Ps3 => "PS3",
        }
    }

    fn nota(self) -> &'static str {
        match self {
            Clase::Ps5 => t!("agregar.nota_ps5"),
            Clase::Ps4 => t!("agregar.nota_ps4"),
            Clase::Xbox => t!("agregar.nota_xbox"),
            Clase::Captura => t!("agregar.nota_captura"),
            Clase::Ps3 => t!("ps3.nota"),
        }
    }

    pub fn es_ps(self) -> bool {
        matches!(self, Clase::Ps5 | Clase::Ps4)
    }

    /// Lo que se ve con el visor de la capturadora (la capturadora y la PS3).
    pub fn por_capturadora(self) -> bool {
        matches!(self, Clase::Captura | Clase::Ps3)
    }

    /// Qué llega por la capturadora (solo tiene sentido si [`Clase::por_capturadora`]): la
    /// PS3, o lo elegido en «Tu consola» para la capturadora HDMI.
    fn fuente(self, elegida: Fuente) -> Fuente {
        if self == Clase::Ps3 {
            Fuente::Ps3
        } else {
            elegida
        }
    }

    fn tipo(self) -> Option<TipoConsola> {
        match self {
            Clase::Ps5 => Some(TipoConsola::Ps5),
            Clase::Ps4 => Some(TipoConsola::Ps4),
            Clase::Xbox => Some(TipoConsola::XboxSeries),
            Clase::Captura => None,
            Clase::Ps3 => Some(TipoConsola::Ps3),
        }
    }
}

/// Un paso del asistente.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paso {
    Que,
    Cuenta,
    /// Extra: cómo se conecta la PS3 a la capturadora.
    Conexion,
    /// Extra: qué consola va a la capturadora HDMI.
    QueConsola,
    Consola,
    Codigo,
    Listo,
}

/// Los pasos según lo que se agrega (sin elegir todavía, los de una PlayStation).
pub fn pasos(clase: Option<Clase>) -> &'static [Paso] {
    match clase {
        None | Some(Clase::Ps5 | Clase::Ps4) => &[
            Paso::Que,
            Paso::Cuenta,
            Paso::Consola,
            Paso::Codigo,
            Paso::Listo,
        ],
        Some(Clase::Xbox) => &[Paso::Que, Paso::Cuenta, Paso::Consola, Paso::Listo],
        Some(Clase::Captura) => &[Paso::Que, Paso::QueConsola, Paso::Consola, Paso::Listo],
        Some(Clase::Ps3) => &[Paso::Que, Paso::Conexion, Paso::Consola, Paso::Listo],
    }
}

fn nombre_paso(paso: Paso, clase: Option<Clase>) -> &'static str {
    match paso {
        Paso::Que => t!("agregar.paso_que"),
        Paso::Cuenta => t!("agregar.paso_cuenta"),
        Paso::Conexion => t!("ps3.paso_conexion"),
        Paso::QueConsola => t!("agregar.paso_consola"),
        Paso::Consola if clase.is_some_and(Clase::por_capturadora) => {
            t!("agregar.paso_dispositivo")
        }
        Paso::Consola => t!("agregar.paso_consola"),
        Paso::Codigo => t!("agregar.paso_codigo"),
        Paso::Listo => t!("agregar.paso_listo"),
    }
}

fn indice(clase: Option<Clase>, paso: Paso) -> usize {
    pasos(clase).iter().position(|p| *p == paso).unwrap_or(0)
}

fn paso_actual(shell: &AppShell) -> Paso {
    let p = pasos(shell.regist_wizard.clase);
    p[shell.regist_wizard.step.min(p.len() - 1)]
}

fn ir_a(shell: &mut AppShell, paso: Paso, cx: &mut Context<AppShell>) {
    shell.regist_wizard.step = indice(shell.regist_wizard.clase, paso);
    shell.regist_wizard.enfocar = true;
    cx.notify();
}

/// La versión que anuncia la consola, como la pide el registro. Una PS5 es siempre la misma; en
/// una PS4 sin versión conocida, la más común (≥ 8.0).
pub fn objetivo(h: &chiaki_core::discovery::DiscoveryHost) -> Target {
    if h.is_ps5() {
        return Target::Ps5One;
    }
    match Target::from_i32(h.system_version_target().value() as i32) {
        t @ (Target::Ps4Eight | Target::Ps4Nine | Target::Ps4Ten) => t,
        _ => Target::Ps4Ten,
    }
}

/// Lo que hace falta para la clase elegida, sin consola elegida todavía.
fn objetivo_por_defecto(clase: Clase) -> Target {
    if clase == Clase::Ps5 {
        Target::Ps5One
    } else {
        Target::Ps4Ten
    }
}

// ---------------------------------------------------------------------------
// Abrir y cerrar
// ---------------------------------------------------------------------------

/// «Vincular» una consola que ya se ve en Inicio: el asistente salta a lo que falta (con la
/// cuenta lista, directo al código).
pub fn vincular(shell: &mut AppShell, e: &ConsoleEntry, cx: &mut Context<AppShell>) {
    regist_wizard::open(shell, cx);
    let clase = if e.ps5 { Clase::Ps5 } else { Clase::Ps4 };
    shell.regist_wizard.clase = Some(clase);
    shell.regist_wizard.target = objetivo_por_defecto(clase);
    let paso = if e.addr.is_empty() {
        Paso::Cuenta
    } else {
        elegir_consola(shell, &e.addr);
        if cuenta_ps_lista(shell) {
            Paso::Codigo
        } else {
            Paso::Cuenta
        }
    };
    ir_a(shell, paso, cx);
}

fn cerrar(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    shell.show_regist_wizard = false;
    shell.regist_wizard.regist = None;
    cx.notify();
}

/// Atrás (o Esc): un paso para atrás; desde el primero, se cierra.
pub fn atras(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    let corriendo = shell
        .regist_wizard
        .regist
        .as_ref()
        .is_some_and(|r| r.snapshot().running);
    match paso_actual(shell) {
        Paso::Que => cerrar(shell, cx),
        // Mientras se vincula no se vuelve (el hilo termina solo); después, al código.
        Paso::Listo if corriendo => {}
        Paso::Listo if shell.regist_wizard.clase.is_some_and(Clase::es_ps) => {
            otro_codigo(shell, cx)
        }
        Paso::Listo => cerrar(shell, cx),
        _ if shell.regist_wizard.step <= 1 => {
            shell.regist_wizard.clase = None;
            shell.regist_wizard.step = 0;
            shell.regist_wizard.enfocar = true;
            cx.notify();
        }
        _ => {
            shell.regist_wizard.step -= 1;
            shell.regist_wizard.enfocar = true;
            cx.notify();
        }
    }
}

fn elegir_clase(shell: &mut AppShell, clase: Clase, cx: &mut Context<AppShell>) {
    let w = &mut shell.regist_wizard;
    w.clase = Some(clase);
    w.elegida = None;
    w.ip_a_mano = false;
    w.target = objetivo_por_defecto(clase);
    w.host = regist_wizard::BROADCAST.into();
    w.step = 1;
    w.enfocar = true;
    if clase.por_capturadora() {
        // Con una sola capturadora, ya queda elegida.
        w.elegida = crate::capturadora::todas(cx).into_iter().next();
    }
    // Extra: la consola que ya tenía la capturadora elegida (si es una de las de HDMI).
    w.fuente_captura = Fuente::Desconocida;
    if clase == Clase::Captura {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let antes = chiaki_settings::captura::de_ajustes(&s, &s.plus_captura_dispositivo());
        if Fuente::POR_HDMI.contains(&antes) {
            shell.regist_wizard.fuente_captura = antes;
        }
    }
    cx.notify();
}

fn elegir_consola(shell: &mut AppShell, addr: &str) {
    let target = shell
        .backend
        .discovery()
        .hosts()
        .into_iter()
        .find(|h| h.host_addr == addr)
        .map(|h| objetivo(&h));
    let w = &mut shell.regist_wizard;
    w.elegida = Some(addr.to_owned());
    w.ip_a_mano = false;
    w.host = addr.to_owned();
    if let Some(t) = target {
        w.target = t;
    }
}

fn otro_codigo(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    shell.regist_wizard.pin.clear();
    shell.regist_wizard.regist = None;
    shell.regist_wizard.detalles = false;
    ir_a(shell, Paso::Codigo, cx);
}

// ---------------------------------------------------------------------------
// Qué falta para seguir
// ---------------------------------------------------------------------------

fn cuenta_ps_lista(shell: &AppShell) -> bool {
    chiaki_settings::psn::account_id_to_bytes(shell.regist_wizard.account_id.trim()).is_some()
}

/// `Some(texto)` del botón para seguir, o `None` si en este paso no hay (Qué conectas, Listo).
fn siguiente_texto(shell: &AppShell) -> Option<&'static str> {
    let clase = shell.regist_wizard.clase?;
    let p = pasos(Some(clase));
    let i = shell.regist_wizard.step;
    if i == 0 || i + 1 >= p.len() {
        return None;
    }
    Some(if i + 2 == p.len() {
        match clase {
            Clase::Ps5 | Clase::Ps4 => t!("agregar.vincular"),
            Clase::Xbox => t!("agregar.agregar"),
            Clase::Captura | Clase::Ps3 => t!("agregar.usar_esta"),
        }
    } else {
        t!("regist.next")
    })
}

fn puede_seguir(shell: &AppShell, cx: &mut Context<AppShell>) -> bool {
    let w = &shell.regist_wizard;
    let Some(clase) = w.clase else { return false };
    match paso_actual(shell) {
        Paso::Que | Paso::Listo => false,
        // Solo es la guía de los cables.
        Paso::Conexion => true,
        Paso::QueConsola => w.fuente_captura != Fuente::Desconocida,
        Paso::Cuenta if clase.es_ps() => cuenta_ps_lista(shell),
        Paso::Cuenta => crate::pages::settings::xbox::conectado(),
        Paso::Consola if clase.es_ps() => {
            w.elegida.is_some() || (w.ip_a_mano && !w.host.trim().is_empty())
        }
        Paso::Consola if clase == Clase::Xbox => w.elegida.as_ref().is_some_and(|id| {
            crate::pages::inicio_xbox::consolas(cx)
                .iter()
                .any(|c| &c.id == id)
        }),
        Paso::Consola => w.elegida.is_some(),
        Paso::Codigo => {
            regist_wizard::auth_valid(shell)
                && !w.regist.as_ref().is_some_and(|r| r.snapshot().running)
        }
    }
}

fn siguiente(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    if !puede_seguir(shell, cx) {
        return;
    }
    let clase = shell.regist_wizard.clase;
    match paso_actual(shell) {
        Paso::Codigo => {
            if regist_wizard::start_regist(shell, cx) {
                shell.regist_wizard.detalles = false;
                ir_a(shell, Paso::Listo, cx);
            }
        }
        Paso::Consola if clase.is_some_and(Clase::por_capturadora) => {
            let nombre = shell.regist_wizard.elegida.clone().unwrap_or_default();
            let elegida = shell.regist_wizard.fuente_captura;
            let fuente = clase.map(|c| c.fuente(elegida)).unwrap_or_default();
            crate::capturadora::preferir_con_fuente(shell.backend.settings(), &nombre, fuente, cx);
            ir_a(shell, Paso::Listo, cx);
        }
        _ => {
            shell.regist_wizard.step += 1;
            shell.regist_wizard.enfocar = true;
            cx.notify();
        }
    }
}

// ---------------------------------------------------------------------------
// La pantalla
// ---------------------------------------------------------------------------

fn texto(s: impl Into<SharedString>) -> gpui::Div {
    div().child(s.into())
}

fn titulo(s: impl Into<SharedString>) -> gpui::Div {
    texto(s)
        .text_size(px(theme::SIZE_DISPLAY))
        .font_family(theme::FONT_DISPLAY)
        .font_weight(FontWeight(theme::WEIGHT_DISPLAY))
}

fn secundario(s: impl Into<SharedString>) -> gpui::Div {
    texto(s).text_color(theme::text_secondary())
}

fn enlace(
    id: impl Into<gpui::ElementId>,
    s: &'static str,
    f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .tab_index(0)
        .cursor_pointer()
        .rounded(px(theme::RADIUS_SM))
        .px(px(theme::SP_1))
        .border_2()
        .border_color(gpui::transparent_black())
        .text_color(theme::accent_soft())
        .font_weight(FontWeight(theme::WEIGHT_HEADLINE))
        .hover(|s| s.underline())
        .focus(|s| s.border_color(theme::accent()))
        .on_click(f)
        .child(s)
}

/// Una tarjeta elegible (clase, consola, capturadora): con el foco o elegida, borde de acento.
fn elegible(
    id: impl Into<gpui::ElementId>,
    foco: &FocusHandle,
    elegida: bool,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .track_focus(foco)
        .cursor_pointer()
        .rounded(px(theme::RADIUS_LG))
        .bg(theme::surface())
        .border_2()
        .border_color(if elegida {
            theme::accent()
        } else {
            theme::surface2()
        })
        .hover(|s| s.border_color(theme::accent_soft()))
        .focus(|s| s.border_color(theme::accent()))
}

/// Todo el asistente, encima de la ventana.
pub fn capa(shell: &mut AppShell, window: &mut Window, cx: &mut Context<AppShell>) -> AnyElement {
    // La cuenta de PSN puede llegar mientras tanto (el inicio de sesión corre aparte).
    if !shell.regist_wizard.id_a_mano {
        let id = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .psn_account_id();
        shell.regist_wizard.account_id = id;
    }
    let clase = shell.regist_wizard.clase;
    let paso = paso_actual(shell);
    let i_paso = shell.regist_wizard.step.min(pasos(clase).len() - 1);

    let cuerpo = match paso {
        Paso::Que => paso_que(shell, cx),
        Paso::Cuenta if clase == Some(Clase::Xbox) => paso_cuenta_xbox(shell, cx),
        Paso::Cuenta => paso_cuenta_ps(shell, cx),
        Paso::Conexion => paso_conexion_ps3(),
        Paso::QueConsola => paso_que_consola(shell, cx),
        Paso::Consola => match clase {
            Some(Clase::Xbox) => paso_consola_xbox(shell, cx),
            Some(Clase::Captura | Clase::Ps3) => paso_capturadora(shell, cx),
            _ => paso_consola_ps(shell, cx),
        },
        Paso::Codigo => paso_codigo(shell, window, cx),
        Paso::Listo => paso_listo(shell, cx),
    };

    let titulo_capa = match clase {
        Some(c) => t!("agregar.titulo_de", nombre = c.nombre()),
        None => t!("agregar.titulo").to_owned(),
    };

    let barra_pasos = div()
        .flex()
        .gap_2()
        .w_full()
        .children(pasos(clase).iter().enumerate().map(|(i, p)| {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().h(px(6.0)).rounded_full().bg(if i <= i_paso {
                    theme::accent()
                } else {
                    theme::surface2()
                }))
                .child(
                    texto(nombre_paso(*p, clase))
                        .text_size(px(13.0))
                        .font_weight(FontWeight(theme::WEIGHT_HEADLINE))
                        .text_color(if i == i_paso {
                            theme::text_primary()
                        } else {
                            theme::text_secondary()
                        }),
                )
        }));

    let pie = siguiente_texto(shell).map(|siguiente_label| {
        let foco = shell.regist_wizard.focos.de(FOCO_SIGUIENTE, cx);
        let listo = puede_seguir(shell, cx);
        div()
            .flex()
            .justify_between()
            .items_center()
            .child(
                Button::new("agregar-atras", t!("regist.back"))
                    .variant(ButtonVariant::Ghost)
                    .on_click(cx.listener(|shell, _, _, cx| atras(shell, cx))),
            )
            .child(
                Button::new("agregar-siguiente", siguiente_label)
                    .variant(ButtonVariant::Primary)
                    .disabled(!listo)
                    .focus_handle(foco)
                    .on_click(cx.listener(|shell, _, _, cx| siguiente(shell, cx))),
            )
    });

    // Al cambiar de paso, el foco va a lo primero que se usa en él.
    if std::mem::take(&mut shell.regist_wizard.enfocar) {
        let foco = foco_inicial(shell, paso, cx);
        window.defer(cx, move |window, _| foco.focus(window));
    }

    let cerrar_texto = if paso == Paso::Listo {
        t!("agregar.cerrar")
    } else {
        t!("common.cancel")
    };

    div()
        .id("agregar")
        .absolute()
        .inset_0()
        .occlude()
        .bg(theme::bg())
        .overflow_y_scroll()
        .flex()
        .justify_center()
        .child(
            div()
                .w_full()
                .max_w(px(880.0))
                .flex()
                .flex_col()
                .gap(px(28.0))
                .px(px(theme::SP_5))
                .pt(px(40.0))
                .pb(px(56.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_4()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(crate::mascota::imagen(
                                    crate::mascota::Pose::Cabeza,
                                    40.0,
                                    40.0,
                                ))
                                .child(
                                    texto(titulo_capa)
                                        .text_size(px(26.0))
                                        .font_family(theme::FONT_DISPLAY)
                                        .font_weight(FontWeight(theme::WEIGHT_DISPLAY)),
                                ),
                        )
                        .child(
                            Button::new("agregar-cerrar", cerrar_texto)
                                .variant(ButtonVariant::Ghost)
                                .on_click(cx.listener(|shell, _, _, cx| cerrar(shell, cx))),
                        ),
                )
                .child(barra_pasos)
                .child(cuerpo)
                .children(pie),
        )
        .into_any_element()
}

// Focos fijos del asistente (los de las listas van a partir de `FOCO_LISTA`).
const FOCO_SIGUIENTE: usize = 0;
const FOCO_ENTRAR: usize = 1;
const FOCO_LISTO: usize = 2;
const FOCO_CLASE: usize = 10;
const FOCO_LISTA: usize = 20;

fn foco_inicial(shell: &mut AppShell, paso: Paso, cx: &mut Context<AppShell>) -> FocusHandle {
    let w = &mut shell.regist_wizard;
    match paso {
        Paso::Que => w.focos.de(FOCO_CLASE, cx),
        Paso::Cuenta => {
            let lista = if w.clase == Some(Clase::Xbox) {
                crate::pages::settings::xbox::conectado()
            } else {
                chiaki_settings::psn::account_id_to_bytes(w.account_id.trim()).is_some()
            };
            w.focos
                .de(if lista { FOCO_SIGUIENTE } else { FOCO_ENTRAR }, cx)
        }
        Paso::Conexion => w.focos.de(FOCO_SIGUIENTE, cx),
        Paso::QueConsola => {
            let i = Fuente::POR_HDMI
                .iter()
                .position(|f| *f == w.fuente_captura)
                .unwrap_or(0);
            w.focos.de(FOCO_LISTA + i, cx)
        }
        Paso::Consola => w.focos.de(FOCO_LISTA, cx),
        Paso::Codigo => w.codigo_focus.clone(),
        Paso::Listo => w.focos.de(FOCO_LISTO, cx),
    }
}

// ---------------------------------------------------------------------------
// Qué conectas
// ---------------------------------------------------------------------------

fn paso_que(shell: &mut AppShell, cx: &mut Context<AppShell>) -> AnyElement {
    let invitado = crate::perfiles::es_invitado(
        &shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner()),
    );
    let tarjetas: Vec<AnyElement> = Clase::ofrecidas(invitado)
        .into_iter()
        .enumerate()
        .map(|(i, clase)| {
            let foco = shell.regist_wizard.focos.de(FOCO_CLASE + i, cx);
            let icono: AnyElement = match clase.tipo() {
                Some(tipo) => crate::consola::icono_consola(tipo, 40.0, theme::accent_soft())
                    .into_any_element(),
                None => icons::icon(icons::paths::CAPTURA, 36.0, theme::accent_soft())
                    .into_any_element(),
            };
            elegible(("agregar-clase", i), &foco, false)
                .w(px(200.0))
                .flex_grow()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .p(px(22.0))
                .on_click(cx.listener(move |shell, _, _, cx| elegir_clase(shell, clase, cx)))
                .child(
                    div()
                        .size(px(64.0))
                        .rounded(px(theme::RADIUS_LG))
                        .bg(theme::surface2())
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icono),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            texto(clase.nombre())
                                .text_size(px(18.0))
                                .font_family(theme::FONT_DISPLAY)
                                .font_weight(FontWeight(theme::WEIGHT_DISPLAY)),
                        )
                        .child(secundario(clase.nota())),
                )
                .into_any_element()
        })
        .collect();
    div()
        .flex()
        .flex_col()
        .gap(px(18.0))
        .child(titulo(t!("agregar.que_titulo")))
        .child(div().flex().flex_wrap().gap(px(14.0)).children(tarjetas))
        .child(secundario(t!("agregar.ps4_version")))
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Tu cuenta
// ---------------------------------------------------------------------------

/// La tarjeta de «sesión iniciada»: ícono, nombre y estado, y un botón a la derecha.
fn tarjeta_sesion(nombre: String, boton: Button) -> AnyElement {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(14.0))
        .px(px(20.0))
        .py(px(18.0))
        .rounded(px(theme::RADIUS_LG))
        .bg(theme::surface())
        .border_2()
        .border_color(theme::success())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(14.0))
                .child(
                    div()
                        .size(px(48.0))
                        .rounded_full()
                        .bg(theme::surface2())
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icons::icon(icons::paths::CHECK, 22.0, theme::success())),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            texto(nombre)
                                .font_family(theme::FONT_DISPLAY)
                                .font_weight(FontWeight(theme::WEIGHT_DISPLAY)),
                        )
                        .child(
                            texto(t!("agregar.cuenta_lista"))
                                .text_color(theme::success())
                                .font_weight(FontWeight(theme::WEIGHT_HEADLINE)),
                        ),
                ),
        )
        .child(boton)
        .into_any_element()
}

/// La tarjeta para entrar: botón grande y de dónde sale la página.
fn tarjeta_entrar(boton: Button, donde: &'static str, extra: Option<AnyElement>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(14.0))
        .p(px(theme::SP_5))
        .rounded(px(theme::RADIUS_LG))
        .bg(theme::surface())
        .border_1()
        .border_color(theme::surface2())
        .child(boton)
        .child(secundario(donde))
        .children(extra)
        .into_any_element()
}

fn paso_cuenta_ps(shell: &mut AppShell, cx: &mut Context<AppShell>) -> AnyElement {
    let lista = cuenta_ps_lista(shell) && !shell.regist_wizard.id_a_mano;
    let foco_entrar = shell.regist_wizard.focos.de(FOCO_ENTRAR, cx);
    let entrar = |id: &'static str, label: &'static str, variant: ButtonVariant| {
        Button::new(id, label)
            .variant(variant)
            .focus_handle(foco_entrar.clone())
            .on_click(cx.listener(|shell, _, _, _| {
                shell.regist_wizard.id_a_mano = false;
                crate::psn_login::start_psn_login_for_settings(
                    shell.backend.settings().clone(),
                    shell.backend.event_sender(),
                );
            }))
    };
    let contenido = if lista {
        tarjeta_sesion(
            t!("agregar.cuenta_ps_nombre").to_owned(),
            entrar(
                "agregar-otra-cuenta",
                t!("agregar.otra_cuenta"),
                ButtonVariant::Ghost,
            ),
        )
    } else {
        let a_mano = shell.regist_wizard.id_a_mano;
        let extra = if a_mano {
            let account = shell.regist_wizard.account_id.clone();
            let invalido = !account.trim().is_empty() && !cuenta_ps_lista(shell);
            let weak = cx.entity().downgrade();
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    texto(t!("regist.account_id")).font_weight(FontWeight(theme::WEIGHT_HEADLINE)),
                )
                .child(
                    TextField::new("agregar-id-cuenta")
                        .value(account)
                        .placeholder(t!("regist.account_id_placeholder"))
                        .width(340.0)
                        .focus_handle(shell.regist_wizard.account_focus.clone())
                        .on_change(cambio(&weak, |shell, v| shell.regist_wizard.account_id = v)),
                )
                .child(secundario(t!("regist.account_id_hint")).text_size(px(theme::SIZE_CAPTION)))
                .when(invalido, |el| {
                    el.child(texto(t!("regist.account_id_invalid")).text_color(theme::danger()))
                })
                .into_any_element()
        } else {
            enlace(
                "agregar-id-a-mano",
                t!("agregar.id_a_mano"),
                cx.listener(|shell, _, window, cx| {
                    shell.regist_wizard.id_a_mano = true;
                    shell.regist_wizard.account_id.clear();
                    shell.regist_wizard.account_focus.focus(window);
                    cx.notify();
                }),
            )
            .into_any_element()
        };
        tarjeta_entrar(
            entrar(
                "agregar-entrar-psn",
                t!("agregar.entrar_psn"),
                ButtonVariant::Primary,
            ),
            t!("agregar.entrar_donde"),
            Some(extra),
        )
    };
    div()
        .flex()
        .flex_col()
        .gap(px(18.0))
        .child(titulo(t!("agregar.cuenta_ps_titulo")))
        .child(secundario(t!("agregar.cuenta_ps_porque")).max_w(px(640.0)))
        .child(contenido)
        .into_any_element()
}

fn paso_cuenta_xbox(shell: &mut AppShell, cx: &mut Context<AppShell>) -> AnyElement {
    let foco_entrar = shell.regist_wizard.focos.de(FOCO_ENTRAR, cx);
    let entrar = |id: &'static str, label: &'static str, variant: ButtonVariant| {
        Button::new(id, label)
            .variant(variant)
            .focus_handle(foco_entrar.clone())
            .on_click(cx.listener(|shell, _, _, cx| {
                crate::pages::settings::xbox::iniciar_sesion(shell, cx)
            }))
    };
    let contenido = if crate::pages::settings::xbox::conectado() {
        let streamer = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .streamer_mode();
        let nombre = match crate::pages::settings::xbox::gamertag() {
            Some(g) if !g.is_empty() && !streamer => {
                t!("settings.extras.xbox_signed_in", gamertag = g)
            }
            _ => t!("settings.extras.xbox_signed_in_anon").to_owned(),
        };
        tarjeta_sesion(
            nombre,
            entrar(
                "agregar-otra-xbox",
                t!("agregar.otra_cuenta"),
                ButtonVariant::Ghost,
            ),
        )
    } else {
        tarjeta_entrar(
            entrar(
                "agregar-entrar-xbox",
                t!("settings.extras.xbox_login"),
                ButtonVariant::Primary,
            ),
            t!("agregar.entrar_donde"),
            None,
        )
    };
    div()
        .flex()
        .flex_col()
        .gap(px(18.0))
        .child(titulo(t!("agregar.cuenta_xbox_titulo")))
        .child(secundario(t!("agregar.cuenta_xbox_porque")).max_w(px(640.0)))
        .child(contenido)
        .child(secundario(t!("agregar.cuenta_xbox_compartida")).text_size(px(theme::SIZE_CAPTION)))
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Tu consola / Dispositivo
// ---------------------------------------------------------------------------

/// Una fila de la lista: punto de elegida, nombre y detalle, y el estado a la derecha.
fn fila(
    id: (&'static str, usize),
    foco: &FocusHandle,
    elegida: bool,
    nombre: String,
    detalle: String,
    estado: Option<(StatusKind, String)>,
) -> gpui::Stateful<gpui::Div> {
    let borde = if elegida {
        theme::accent()
    } else {
        theme::text_disabled()
    };
    elegible(id, foco, elegida)
        .flex()
        .items_center()
        .gap(px(14.0))
        .px(px(18.0))
        .py(px(theme::SP_4))
        .child(
            div()
                .size(px(22.0))
                .flex_none()
                .rounded_full()
                .border_2()
                .border_color(borde)
                .flex()
                .items_center()
                .justify_center()
                .when(elegida, |el| {
                    el.child(div().size(px(10.0)).rounded_full().bg(theme::accent()))
                }),
        )
        .child(
            div()
                .flex_grow()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    texto(nombre)
                        .font_family(theme::FONT_DISPLAY)
                        .font_weight(FontWeight(theme::WEIGHT_DISPLAY)),
                )
                .child(secundario(detalle)),
        )
        .children(estado.map(|(kind, label)| {
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_color(theme::text_secondary())
                .child(div().size(px(8.0)).rounded_full().bg(color_estado(kind)))
                .child(label)
        }))
}

fn color_estado(kind: StatusKind) -> gpui::Hsla {
    match kind {
        StatusKind::Ready => theme::success(),
        StatusKind::Standby => theme::warn(),
        StatusKind::Unregistered => theme::accent_soft(),
        StatusKind::Offline => theme::text_disabled(),
    }
}

/// Un recuadro de aviso con su título (el de «¿No aparece?» y el de la PS3 por HDMI).
fn recuadro(titulo_recuadro: &'static str, texto_recuadro: &'static str) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .px(px(18.0))
        .py(px(14.0))
        .rounded(px(theme::RADIUS_MD))
        .bg(theme::warn().opacity(0.08))
        .border_1()
        .border_color(theme::warn().opacity(0.3))
        .child(
            texto(titulo_recuadro)
                .font_weight(FontWeight(theme::WEIGHT_HEADLINE))
                .text_color(theme::warn()),
        )
        .child(secundario(texto_recuadro))
}

/// «¿No aparece?»: la ayuda de abajo de la lista, con un enlace opcional.
fn ayuda(texto_ayuda: &'static str, extra: Option<AnyElement>) -> AnyElement {
    recuadro(t!("agregar.no_aparece"), texto_ayuda)
        .children(extra)
        .into_any_element()
}

/// Instrucciones numeradas (las del código de la consola y las de los cables de la PS3).
fn pasos_numerados(instrucciones: impl IntoIterator<Item = &'static str>) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .children(instrucciones.into_iter().enumerate().map(|(i, s)| {
            div()
                .flex()
                .gap_3()
                .items_start()
                .child(
                    div()
                        .size(px(28.0))
                        .flex_none()
                        .rounded_full()
                        .bg(theme::surface2())
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(theme::accent_soft())
                        .font_family(theme::FONT_DISPLAY)
                        .font_weight(FontWeight(theme::WEIGHT_DISPLAY))
                        .text_size(px(theme::SIZE_BODY))
                        .child((i + 1).to_string()),
                )
                .child(div().pt(px(3.0)).child(s))
        }))
}

fn buscando(texto_linea: &'static str) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .text_color(theme::text_secondary())
        .child(
            div()
                .size(px(10.0))
                .rounded_full()
                .bg(theme::success())
                .border_4()
                .border_color(theme::success().opacity(0.2)),
        )
        .child(texto_linea)
        .into_any_element()
}

fn vacio(texto_vacio: String) -> AnyElement {
    div()
        .px(px(18.0))
        .py(px(theme::SP_4))
        .rounded(px(theme::RADIUS_LG))
        .border_1()
        .border_color(theme::surface2())
        .text_color(theme::text_secondary())
        .child(texto_vacio)
        .into_any_element()
}

fn paso_consola_ps(shell: &mut AppShell, cx: &mut Context<AppShell>) -> AnyElement {
    let clase = shell.regist_wizard.clase.unwrap_or(Clase::Ps5);
    let quiere_ps5 = clase == Clase::Ps5;
    let streamer = shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .streamer_mode();
    // Las de la red (como en Consolas: sin las ocultas), las sin vincular primero.
    let mut encontradas: Vec<ConsoleEntry> = crate::pages::home::console_entries(shell)
        .into_iter()
        .filter(|e| !e.psn && e.manual.is_none() && e.ps5 == quiere_ps5)
        .collect();
    encontradas.sort_by_key(|e| e.registered.is_some());
    let elegida = shell.regist_wizard.elegida.clone();
    let filas: Vec<AnyElement> = encontradas
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let foco = shell.regist_wizard.focos.de(FOCO_LISTA + i, cx);
            let es = elegida.as_deref() == Some(e.addr.as_str());
            let estado = if e.registered.is_some() {
                (StatusKind::Ready, t!("agregar.ya_vinculada").to_owned())
            } else {
                (e.status, e.status_label.to_owned())
            };
            let addr = e.addr.clone();
            fila(
                ("agregar-consola", i),
                &foco,
                es,
                e.name.clone(),
                t!(
                    "agregar.en_tu_red",
                    direccion = crate::plus::direccion_visible(streamer, &e.addr)
                ),
                Some(estado),
            )
            .on_click(cx.listener(move |shell, _, _, cx| {
                // Elegirla otra vez (o ✕ sobre la elegida) sigue al paso siguiente.
                let otra_vez = shell.regist_wizard.elegida.as_deref() == Some(addr.as_str());
                elegir_consola(shell, &addr);
                if otra_vez {
                    siguiente(shell, cx);
                }
                cx.notify();
            }))
            .into_any_element()
        })
        .collect();

    let ip_a_mano = shell.regist_wizard.ip_a_mano;
    let extra: AnyElement = if ip_a_mano {
        let weak = cx.entity().downgrade();
        let host = shell.regist_wizard.host.clone();
        let mut caja = div()
            .flex()
            .flex_col()
            .gap_2()
            .pt_2()
            .child(texto(t!("regist.host_address")).font_weight(FontWeight(theme::WEIGHT_HEADLINE)))
            .child(
                TextField::new("agregar-ip")
                    .value(host)
                    .placeholder("192.168.0.10")
                    .width(300.0)
                    .focus_handle(shell.regist_wizard.host_focus.clone())
                    .on_change(cambio(&weak, |shell, v| shell.regist_wizard.host = v)),
            )
            .child(secundario(t!("regist.host_hint")).text_size(px(theme::SIZE_CAPTION)));
        // Sin la consola a la vista no se sabe la versión de una PS4: se elige (la de ≥ 8.0
        // es la de casi todas).
        if clase == Clase::Ps4 {
            let actual = shell.regist_wizard.target;
            caja = caja
                .child(
                    texto(t!("agregar.version_ps4"))
                        .font_weight(FontWeight(theme::WEIGHT_HEADLINE))
                        .pt_2(),
                )
                .child(
                    div().flex().flex_wrap().gap_2().children(
                        regist_wizard::target_presets()
                            .into_iter()
                            .filter(|(t, _, _)| !t.is_ps5())
                            .rev()
                            .enumerate()
                            .map(|(i, (target, label, _))| {
                                Button::new(("agregar-version", i), label)
                                    .variant(if actual == target {
                                        ButtonVariant::Primary
                                    } else {
                                        ButtonVariant::Ghost
                                    })
                                    .on_click(cx.listener(move |shell, _, _, cx| {
                                        shell.regist_wizard.target = target;
                                        cx.notify();
                                    }))
                            }),
                    ),
                );
        }
        caja.into_any_element()
    } else {
        enlace(
            "agregar-escribir-ip",
            t!("agregar.escribir_ip"),
            cx.listener(|shell, _, window, cx| {
                let w = &mut shell.regist_wizard;
                w.ip_a_mano = true;
                w.elegida = None;
                w.host.clear();
                w.host_focus.focus(window);
                cx.notify();
            }),
        )
        .into_any_element()
    };

    div()
        .flex()
        .flex_col()
        .gap(px(18.0))
        .child(titulo(t!("agregar.consola_titulo")))
        .child(buscando(t!("agregar.buscando")))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .when(filas.is_empty(), |el| {
                    el.child(vacio(t!("agregar.ninguna_ps", nombre = clase.nombre())))
                })
                .children(filas),
        )
        .child(ayuda(t!("agregar.ayuda_ps"), Some(extra)))
        .into_any_element()
}

fn paso_consola_xbox(shell: &mut AppShell, cx: &mut Context<AppShell>) -> AnyElement {
    let consolas = crate::pages::inicio_xbox::consolas(cx);
    if shell.regist_wizard.elegida.is_none() {
        shell.regist_wizard.elegida = consolas.first().map(|c| c.id.clone());
    }
    let elegida = shell.regist_wizard.elegida.clone();
    let filas: Vec<AnyElement> = consolas
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let foco = shell.regist_wizard.focos.de(FOCO_LISTA + i, cx);
            let (kind, label) = crate::pages::inicio_xbox::estado(c);
            let id = c.id.clone();
            fila(
                ("agregar-xbox", i),
                &foco,
                elegida.as_deref() == Some(c.id.as_str()),
                c.nombre.clone(),
                t!("agregar.en_tu_cuenta", modelo = c.modelo()),
                Some((kind, label.to_owned())),
            )
            .on_click(cx.listener(move |shell, _, _, cx| {
                let otra_vez = shell.regist_wizard.elegida.as_deref() == Some(id.as_str());
                shell.regist_wizard.elegida = Some(id.clone());
                if otra_vez {
                    siguiente(shell, cx);
                }
                cx.notify();
            }))
            .into_any_element()
        })
        .collect();
    div()
        .flex()
        .flex_col()
        .gap(px(18.0))
        .child(titulo(t!("agregar.consola_titulo")))
        .child(buscando(t!("agregar.de_tu_cuenta")))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .when(filas.is_empty(), |el| {
                    el.child(vacio(t!("agregar.ninguna_xbox").to_owned()))
                })
                .children(filas),
        )
        .child(ayuda(t!("settings.extras.xbox_no_consoles"), None))
        .into_any_element()
}

/// Extra: cómo conectar la PS3. Por HDMI siempre usa HDCP y la capturadora no la ve; por
/// componentes (hasta 1080i) o AV (definición estándar), sí.
fn paso_conexion_ps3() -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(18.0))
        .child(titulo(t!("ps3.conexion_titulo")))
        .child(pasos_numerados([
            t!("ps3.paso1"),
            t!("ps3.paso2"),
            t!("ps3.paso3"),
            t!("ps3.paso4"),
        ]))
        .child(secundario(t!("ps3.calidad")).text_size(px(theme::SIZE_CAPTION)))
        .child(recuadro(t!("ps3.hdmi_titulo"), t!("ps3.hdmi")))
        .into_any_element()
}

/// Extra: el nombre y el detalle de cada consola que se elige para la capturadora HDMI.
fn fila_fuente(f: Fuente) -> (&'static str, &'static str) {
    match f {
        Fuente::Ps5 => ("PS5", t!("captura_consola.ps5")),
        Fuente::Ps4 => ("PS4", t!("captura_consola.ps4")),
        Fuente::Xbox => ("Xbox", t!("captura_consola.xbox")),
        Fuente::Switch => ("Switch", t!("captura_consola.switch")),
        _ => (t!("captura_consola.otra"), t!("captura_consola.otra_desc")),
    }
}

/// Extra: «Tu consola» de la capturadora HDMI. Pulsar otra vez la elegida sigue, como en la
/// lista de capturadoras.
fn paso_que_consola(shell: &mut AppShell, cx: &mut Context<AppShell>) -> AnyElement {
    let elegida = shell.regist_wizard.fuente_captura;
    let filas: Vec<AnyElement> = Fuente::POR_HDMI
        .iter()
        .enumerate()
        .map(|(i, &f)| {
            let foco = shell.regist_wizard.focos.de(FOCO_LISTA + i, cx);
            let (nombre, detalle) = fila_fuente(f);
            fila(
                ("agregar-fuente", i),
                &foco,
                elegida == f,
                nombre.to_owned(),
                detalle.to_owned(),
                None,
            )
            .on_click(cx.listener(move |shell, _, _, cx| {
                let otra_vez = shell.regist_wizard.fuente_captura == f;
                shell.regist_wizard.fuente_captura = f;
                if otra_vez {
                    siguiente(shell, cx);
                }
                cx.notify();
            }))
            .into_any_element()
        })
        .collect();
    div()
        .flex()
        .flex_col()
        .gap(px(18.0))
        .child(titulo(t!("captura_consola.titulo")))
        .child(secundario(t!("captura_consola.porque")))
        .child(div().flex().flex_col().gap(px(10.0)).children(filas))
        .into_any_element()
}

fn paso_capturadora(shell: &mut AppShell, cx: &mut Context<AppShell>) -> AnyElement {
    let todas = crate::capturadora::todas(cx);
    if shell
        .regist_wizard
        .elegida
        .as_ref()
        .is_none_or(|e| !todas.contains(e))
    {
        shell.regist_wizard.elegida = todas.first().cloned();
    }
    let elegida = shell.regist_wizard.elegida.clone();
    let filas: Vec<AnyElement> = todas
        .iter()
        .enumerate()
        .map(|(i, nombre)| {
            let foco = shell.regist_wizard.focos.de(FOCO_LISTA + i, cx);
            let n = nombre.clone();
            fila(
                ("agregar-captura", i),
                &foco,
                elegida.as_deref() == Some(nombre.as_str()),
                nombre.clone(),
                t!("agregar.por_usb").to_owned(),
                Some((StatusKind::Ready, t!("inicio.conectada").to_owned())),
            )
            .on_click(cx.listener(move |shell, _, _, cx| {
                let otra_vez = shell.regist_wizard.elegida.as_deref() == Some(n.as_str());
                shell.regist_wizard.elegida = Some(n.clone());
                if otra_vez {
                    siguiente(shell, cx);
                }
                cx.notify();
            }))
            .into_any_element()
        })
        .collect();
    div()
        .flex()
        .flex_col()
        .gap(px(18.0))
        .child(titulo(t!("agregar.dispositivo_titulo")))
        .child(buscando(t!("agregar.conectados")))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .when(filas.is_empty(), |el| {
                    el.child(vacio(t!("agregar.ninguna_captura").to_owned()))
                })
                .children(filas),
        )
        .child(ayuda(t!("agregar.ayuda_captura"), None))
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Código
// ---------------------------------------------------------------------------

/// Lo que se puede escribir en las casillas: dígitos, sin pasar de 8.
pub fn sumar_digitos(pin: &str, entrada: &str) -> String {
    pin.chars()
        .chain(entrada.chars())
        .filter(char::is_ascii_digit)
        .take(8)
        .collect()
}

fn casillas(shell: &mut AppShell, window: &mut Window, cx: &mut Context<AppShell>) -> AnyElement {
    let pin = shell.regist_wizard.pin.clone();
    let foco = shell.regist_wizard.codigo_focus.clone();
    let enfocado = foco.is_focused(window);
    let digitos: Vec<char> = pin.chars().collect();
    let cursor = digitos.len();
    div()
        .id("agregar-codigo")
        .track_focus(&foco)
        .flex()
        .gap_2()
        .p(px(theme::SP_1))
        .rounded(px(theme::RADIUS_MD))
        .cursor_text()
        .on_click(cx.listener(|shell, _, window, cx| {
            shell.regist_wizard.codigo_focus.focus(window);
            cx.notify();
        }))
        .on_key_down(cx.listener(|shell, ev: &KeyDownEvent, _window, cx| {
            let k = &ev.keystroke;
            let pin = shell.regist_wizard.pin.clone();
            let nuevo = match k.key.as_str() {
                "backspace" => Some(
                    pin.chars()
                        .take(pin.chars().count().saturating_sub(1))
                        .collect(),
                ),
                "delete" => Some(String::new()),
                "v" if k.modifiers.control || k.modifiers.platform => cx
                    .read_from_clipboard()
                    .and_then(|c| c.text())
                    .map(|t| sumar_digitos(&pin, &t)),
                "enter" => {
                    siguiente(shell, cx);
                    cx.stop_propagation();
                    return;
                }
                d if d.chars().count() == 1 && !k.modifiers.control && !k.modifiers.alt => {
                    let s = sumar_digitos(&pin, d);
                    (s != pin).then_some(s)
                }
                _ => None,
            };
            if let Some(nuevo) = nuevo {
                shell.regist_wizard.pin = nuevo;
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .children((0..8).map(|i| {
            let actual = enfocado && i == cursor.min(7);
            div()
                .w(px(44.0))
                .h(px(56.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(theme::RADIUS_MD))
                .bg(theme::surface2())
                .border_2()
                .border_color(if actual {
                    theme::accent()
                } else {
                    theme::outline()
                })
                .text_size(px(26.0))
                .font_family(theme::FONT_DISPLAY)
                .font_weight(FontWeight(theme::WEIGHT_DISPLAY))
                .children(digitos.get(i).map(|d| d.to_string()))
        }))
        .into_any_element()
}

fn paso_codigo(
    shell: &mut AppShell,
    window: &mut Window,
    cx: &mut Context<AppShell>,
) -> AnyElement {
    let ps4 = shell.regist_wizard.clase == Some(Clase::Ps4);
    let instrucciones: [&'static str; 3] = if ps4 {
        [
            t!("agregar.ps4_paso1"),
            t!("agregar.ps4_paso2"),
            t!("agregar.ps4_paso3"),
        ]
    } else {
        [
            t!("agregar.ps5_paso1"),
            t!("agregar.ps5_paso2"),
            t!("agregar.ps5_paso3"),
        ]
    };
    let lista = pasos_numerados(instrucciones).flex_1().min_w(px(280.0));

    let weak = cx.entity().downgrade();
    let w = &shell.regist_wizard;
    let pin_corto = !w.pin.is_empty() && w.pin.len() != 8;
    let mut entrada = div()
        .flex_1()
        .min_w(px(340.0))
        .flex()
        .flex_col()
        .gap_3()
        .child(texto(t!("agregar.codigo_label")).font_weight(FontWeight(theme::WEIGHT_HEADLINE)));
    entrada = entrada.child(casillas(shell, window, cx));
    let w = &shell.regist_wizard;
    entrada =
        entrada.child(secundario(t!("agregar.codigo_dura")).text_size(px(theme::SIZE_CAPTION)));
    if pin_corto {
        entrada = entrada.child(
            texto(t!("regist.pin_invalid"))
                .text_color(theme::danger())
                .text_size(px(theme::SIZE_CAPTION)),
        );
    }
    // PS4 con un sistema anterior a 7.0: piden el ID en línea en vez del ID de cuenta.
    if w.target == Target::Ps4Eight {
        let valor = w.online_id.clone();
        entrada = entrada
            .child(
                texto(t!("regist.online_id"))
                    .font_weight(FontWeight(theme::WEIGHT_HEADLINE))
                    .pt_2(),
            )
            .child(
                TextField::new("agregar-online-id")
                    .value(valor)
                    .placeholder(t!("regist.online_id_placeholder"))
                    .width(300.0)
                    .focus_handle(w.online_focus.clone())
                    .on_change(cambio(&weak, |shell, v| shell.regist_wizard.online_id = v)),
            )
            .child(secundario(t!("regist.online_id_hint")).text_size(px(theme::SIZE_CAPTION)));
    }
    if w.mas_opciones {
        let cpin = w.console_pin.clone();
        let invalido = !cpin.is_empty() && cpin.len() != 4;
        entrada = entrada
            .child(
                texto(t!("regist.console_pin"))
                    .font_weight(FontWeight(theme::WEIGHT_HEADLINE))
                    .pt_2(),
            )
            .child(
                TextField::new("agregar-pin-consola")
                    .value(cpin)
                    .placeholder("0000")
                    .width(140.0)
                    .focus_handle(w.console_pin_focus.clone())
                    .on_change(cambio(&weak, |shell, v| {
                        shell.regist_wizard.console_pin =
                            v.chars().filter(char::is_ascii_digit).take(4).collect();
                    })),
            )
            .child(secundario(t!("regist.console_pin_hint")).text_size(px(theme::SIZE_CAPTION)))
            .when(invalido, |el| {
                el.child(texto(t!("regist.console_pin_invalid")).text_color(theme::danger()))
            });
    } else {
        entrada = entrada.child(enlace(
            "agregar-mas-opciones",
            t!("agregar.mas_opciones"),
            cx.listener(|shell, _, window, cx| {
                shell.regist_wizard.mas_opciones = true;
                shell.regist_wizard.console_pin_focus.focus(window);
                cx.notify();
            }),
        ));
    }

    div()
        .flex()
        .flex_col()
        .gap(px(18.0))
        .child(titulo(t!("agregar.codigo_titulo")))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(theme::SP_5))
                .items_start()
                .child(lista)
                .child(entrada),
        )
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Listo
// ---------------------------------------------------------------------------

/// Lo que se acaba de agregar, como en Inicio (para «Jugar ahora» y la estrella).
fn agregado(shell: &AppShell, cx: &mut Context<AppShell>) -> Option<Dispositivo> {
    let w = &shell.regist_wizard;
    match w.clase? {
        Clase::Ps5 | Clase::Ps4 => {
            let host = w.host.trim();
            crate::pages::home::console_entries(shell)
                .into_iter()
                .find(|e| !e.psn && e.addr == host)
                .map(|e| Dispositivo {
                    id: crate::pages::inicio::id_de(&e),
                    clase: ClaseDispositivo::Ps(Box::new(e)),
                })
        }
        Clase::Xbox => {
            let id = w.elegida.clone()?;
            crate::pages::inicio_xbox::consolas(cx)
                .into_iter()
                .find(|c| c.id == id)
                .map(|c| Dispositivo {
                    id: format!("xbox:{}", c.id),
                    clase: ClaseDispositivo::Xbox(c),
                })
        }
        clase @ (Clase::Captura | Clase::Ps3) => w.elegida.clone().map(|n| Dispositivo {
            id: ID_CAPTURA.to_owned(),
            clase: ClaseDispositivo::Captura(n, clase.fuente(w.fuente_captura)),
        }),
    }
}

fn paso_listo(shell: &mut AppShell, cx: &mut Context<AppShell>) -> AnyElement {
    let clase = shell.regist_wizard.clase.unwrap_or(Clase::Ps5);
    let snapshot = shell.regist_wizard.regist.as_ref().map(|r| r.snapshot());
    let foco_listo = shell.regist_wizard.focos.de(FOCO_LISTO, cx);

    if clase.es_ps() {
        let s = snapshot.clone().unwrap_or_default();
        match &s.result {
            Some(Ok(_)) => {}
            Some(Err(motivo)) => {
                let cancelada = motivo == t!("session.regist_canceled");
                return fallo(shell, cancelada, motivo, &s.lines, foco_listo, cx);
            }
            // Corriendo (o recién pedido).
            None => {
                let nombre = shell
                    .regist_wizard
                    .elegida
                    .as_ref()
                    .and_then(|addr| {
                        crate::pages::home::console_entries(shell)
                            .into_iter()
                            .find(|e| &e.addr == addr)
                            .map(|e| e.name)
                    })
                    .unwrap_or_else(|| clase.nombre().to_owned());
                return div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_4()
                    .py(px(theme::SP_6))
                    .when(crate::mascota::en_pantallas(), |el| {
                        el.child(crate::mascota::imagen(
                            crate::mascota::Pose::Cuerpo,
                            120.0,
                            120.0,
                        ))
                    })
                    .child(titulo(t!("agregar.vinculando", nombre = nombre)))
                    .child(secundario(t!("agregar.vinculando_desc")))
                    .into_any_element();
            }
        }
    }

    let d = agregado(shell, cx);
    // El nombre que dio la consola al vincularse; si no, el de Inicio (o el de la capturadora;
    // la PS3 se llama «PS3», como en Inicio).
    let registrada = snapshot.and_then(|s| s.result).and_then(Result::ok);
    let nombre = match clase {
        Clase::Captura => shell.regist_wizard.elegida.clone(),
        _ => registrada.or_else(|| d.as_ref().map(Dispositivo::nombre)),
    }
    .unwrap_or_else(|| clase.nombre().to_owned());
    let principal = shell
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .plus_inicio_principal();

    let acciones = d.map(|d| {
        let es_principal = !principal.is_empty() && principal == d.id;
        let id = d.id.clone();
        let texto_boton = d.boton().texto();
        let jugar = d.clone();
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_center()
            .gap_3()
            .child(
                Button::new("agregar-jugar", texto_boton)
                    .variant(ButtonVariant::Primary)
                    .focus_handle(foco_listo.clone())
                    .on_click(cx.listener(move |shell, _, _, cx| {
                        cerrar(shell, cx);
                        jugar.usar(shell, cx);
                    })),
            )
            .child(
                div()
                    .id("agregar-principal")
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .gap_2()
                    .px(px(theme::SP_3))
                    .py(px(theme::SP_2))
                    .rounded(px(theme::RADIUS_MD))
                    .border_2()
                    .border_color(theme::surface2())
                    .cursor_pointer()
                    .hover(|s| s.border_color(theme::accent_soft()))
                    .focus(|s| s.border_color(theme::accent()))
                    .on_click(cx.listener(move |shell, _, _, cx| {
                        let nuevo = if es_principal {
                            String::new()
                        } else {
                            id.clone()
                        };
                        crate::pages::portada::hacer_principal(shell, &nuevo, cx);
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
                    .child(if es_principal {
                        t!("agregar.es_principal")
                    } else {
                        t!("inicio.hacer_principal")
                    }),
            )
    });
    let consejo = match clase {
        Clase::Ps5 => Some(t!("agregar.reposo_ps5")),
        Clase::Ps4 => Some(t!("agregar.reposo_ps4")),
        Clase::Ps3 => Some(t!("ps3.sin_imagen")),
        // Extra: el HDCP de la consola que va a la capturadora.
        Clase::Captura => match shell.regist_wizard.fuente_captura {
            Fuente::Ps5 => Some(t!("capture.senal.hdcp_ps5")),
            Fuente::Ps4 => Some(t!("capture.senal.hdcp_ps4")),
            _ => None,
        },
        _ => None,
    };
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap_4()
        .py(px(theme::SP_5))
        .when(crate::mascota::en_pantallas(), |el| {
            el.child(crate::mascota::imagen(
                crate::mascota::Pose::Cuerpo,
                120.0,
                120.0,
            ))
        })
        .child(titulo(t!("agregar.lista", nombre = nombre)))
        .child(secundario(if clase.por_capturadora() {
            t!("agregar.lista_captura_desc")
        } else {
            t!("agregar.lista_desc")
        }))
        .when(acciones.is_none(), |el| {
            // Todavía no se ve en la red (por ejemplo, con una IP a mano): igual quedó guardada.
            el.child(
                Button::new("agregar-listo", t!("agregar.cerrar"))
                    .variant(ButtonVariant::Primary)
                    .focus_handle(foco_listo.clone())
                    .on_click(cx.listener(|shell, _, _, cx| cerrar(shell, cx))),
            )
        })
        .children(acciones)
        .children(consejo.map(|c| {
            secundario(c)
                .text_size(px(theme::SIZE_CAPTION))
                .max_w(px(640.0))
                .pt_2()
        }))
        .into_any_element()
}

fn fallo(
    shell: &mut AppShell,
    cancelada: bool,
    motivo: &str,
    lineas: &[String],
    foco_listo: FocusHandle,
    cx: &mut Context<AppShell>,
) -> AnyElement {
    let detalles = shell.regist_wizard.detalles;
    let (titulo_fallo, desc, boton) = if cancelada {
        (
            t!("agregar.cancelada"),
            t!("agregar.cancelada_desc"),
            t!("agregar.reintentar"),
        )
    } else {
        (
            t!("agregar.no_funciono"),
            t!("agregar.no_funciono_desc"),
            t!("agregar.otro_codigo"),
        )
    };
    let mut tecnico = div()
        .id("agregar-detalles")
        .flex()
        .flex_col()
        .gap_1()
        .max_h(px(220.0))
        .overflow_y_scroll()
        .p(px(theme::SP_2))
        .rounded(px(theme::RADIUS_SM))
        .bg(theme::surface2())
        .text_size(px(theme::SIZE_CAPTION))
        .text_color(theme::text_secondary())
        .child(motivo.to_owned());
    for (i, l) in lineas.iter().enumerate() {
        tecnico = tecnico.child(div().id(("agregar-linea", i)).child(l.clone()));
    }
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p(px(theme::SP_5))
        .rounded(px(theme::RADIUS_LG))
        .bg(theme::danger().opacity(0.08))
        .border_1()
        .border_color(theme::danger().opacity(0.4))
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(icons::icon(icons::paths::INFO, 22.0, theme::danger()))
                .child(
                    texto(titulo_fallo)
                        .text_size(px(theme::SIZE_TITLE))
                        .font_family(theme::FONT_DISPLAY)
                        .font_weight(FontWeight(theme::WEIGHT_DISPLAY)),
                ),
        )
        .child(secundario(desc))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_3()
                .child(
                    Button::new("agregar-otro-codigo", boton)
                        .variant(ButtonVariant::Primary)
                        .focus_handle(foco_listo)
                        .on_click(cx.listener(|shell, _, _, cx| otro_codigo(shell, cx))),
                )
                .child(enlace(
                    "agregar-ver-detalles",
                    if detalles {
                        t!("agregar.ocultar_detalles")
                    } else {
                        t!("agregar.ver_detalles")
                    },
                    cx.listener(|shell, _, _, cx| {
                        shell.regist_wizard.detalles = !shell.regist_wizard.detalles;
                        cx.notify();
                    }),
                )),
        )
        .when(detalles, |el| el.child(tecnico))
        .into_any_element()
}

/// on_change de los campos de texto: el campo no conoce la shell, así que se llega por la
/// referencia débil (igual que en `regist_wizard`).
fn cambio(
    weak: &gpui::WeakEntity<AppShell>,
    f: impl Fn(&mut AppShell, String) + 'static,
) -> impl Fn(&SharedString, &mut Window, &mut App) + 'static {
    let weak = weak.clone();
    move |value, _window, cx| {
        let value = value.to_string();
        let _ = weak.update(cx, |shell, cx| {
            f(shell, value);
            cx.notify();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chiaki_core::discovery::{DiscoveryHost, DiscoveryHostState};

    fn host(version: &str, ps5: bool) -> DiscoveryHost {
        DiscoveryHost {
            state: DiscoveryHostState::Ready,
            host_request_port: 997,
            host_addr: "10.0.0.2".into(),
            system_version: Some(version.into()),
            device_discovery_protocol_version: Some(
                if ps5 { "00030010" } else { "00020020" }.into(),
            ),
            host_name: None,
            host_type: None,
            host_id: None,
            running_app_titleid: None,
            running_app_name: None,
        }
    }

    #[test]
    fn la_version_de_la_ps4_sale_de_la_red() {
        assert_eq!(objetivo(&host("08520011", false)), Target::Ps4Ten);
        assert_eq!(objetivo(&host("07020001", false)), Target::Ps4Nine);
        assert_eq!(objetivo(&host("06720001", false)), Target::Ps4Eight);
        // Sin versión: la más común.
        assert_eq!(objetivo(&host("", false)), Target::Ps4Ten);
    }

    #[test]
    fn una_ps5_es_siempre_la_de_siempre() {
        assert_eq!(objetivo(&host("09060001", true)), Target::Ps5One);
        assert_eq!(objetivo(&host("", true)), Target::Ps5One);
    }

    #[test]
    fn los_pasos_dependen_de_lo_que_se_agrega() {
        assert_eq!(pasos(Some(Clase::Ps4)).len(), 5);
        assert_eq!(
            pasos(Some(Clase::Xbox)),
            [Paso::Que, Paso::Cuenta, Paso::Consola, Paso::Listo]
        );
        assert_eq!(
            pasos(Some(Clase::Captura)),
            [Paso::Que, Paso::QueConsola, Paso::Consola, Paso::Listo]
        );
        assert_eq!(indice(Some(Clase::Captura), Paso::Listo), 3);
        assert!(!pasos(Some(Clase::Xbox)).contains(&Paso::Codigo));
        // La PS3: primero los cables, después la capturadora (sin cuenta ni código).
        assert_eq!(
            pasos(Some(Clase::Ps3)),
            [Paso::Que, Paso::Conexion, Paso::Consola, Paso::Listo]
        );
        for c in [Clase::Ps5, Clase::Ps4, Clase::Xbox, Clase::Captura] {
            assert!(!pasos(Some(c)).contains(&Paso::Conexion), "{c:?}");
        }
        // «Tu consola» de la capturadora: solo la HDMI (la PS3 ya dice cuál es).
        for c in [Clase::Ps5, Clase::Ps4, Clase::Xbox, Clase::Ps3] {
            assert!(!pasos(Some(c)).contains(&Paso::QueConsola), "{c:?}");
        }
    }

    /// La PS3 va por la capturadora: se ofrece donde hay visor (también al invitado, que ya ve
    /// la capturadora), justo antes de ella, y se guarda como su fuente.
    #[test]
    fn la_ps3_va_con_la_capturadora() {
        let hay_visor = cfg!(any(windows, target_os = "linux"));
        for invitado in [false, true] {
            let v = Clase::ofrecidas(invitado);
            assert_eq!(v.contains(&Clase::Ps3), hay_visor);
            assert_eq!(v.contains(&Clase::Captura), hay_visor);
            if hay_visor {
                let i = v.iter().position(|c| *c == Clase::Ps3).unwrap();
                assert_eq!(v.get(i + 1), Some(&Clase::Captura));
            }
        }
        assert!(!Clase::ofrecidas(true).iter().any(|c| c.es_ps()));
        assert!(Clase::Ps3.por_capturadora() && Clase::Captura.por_capturadora());
        assert!(!Clase::Ps3.es_ps());
        assert_eq!(Clase::Ps3.fuente(Fuente::Xbox), Fuente::Ps3);
        assert_eq!(Clase::Captura.fuente(Fuente::Xbox), Fuente::Xbox);
        assert_eq!(Clase::Captura.fuente(Fuente::Desconocida), Fuente::Desconocida);
        // Cada consola de la capturadora HDMI tiene su fila, con nombre y detalle.
        for f in Fuente::POR_HDMI {
            let (nombre, detalle) = fila_fuente(f);
            assert!(!nombre.is_empty() && !detalle.is_empty(), "{f:?}");
        }
        assert_eq!(Clase::Ps3.tipo(), Some(TipoConsola::Ps3));
        assert_eq!(Clase::Ps3.nombre(), TipoConsola::Ps3.nombre());
    }

    #[test]
    fn el_codigo_solo_acepta_ocho_digitos() {
        assert_eq!(sumar_digitos("123", "4"), "1234");
        assert_eq!(sumar_digitos("1234567", "89"), "12345678");
        assert_eq!(sumar_digitos("", "1234-5678 "), "12345678");
        assert_eq!(sumar_digitos("12", "a"), "12");
    }
}
