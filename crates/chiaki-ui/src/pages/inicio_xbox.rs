//! Extra: las Xbox de la cuenta en Inicio (Remote Play de Xbox, en pruebas).
//!
//! La lista sale de la API de Xbox, así que se pide en el fondo al abrir Inicio y se guarda
//! unos minutos. Los errores de la lista solo van al log: los avisos están en Ajustes → Extras
//! → Xbox. Una Xbox apagada se enciende por internet al elegirla ([`encender_y_jugar`]).

use std::sync::Mutex;
use std::time::{Duration, Instant};

use chiaki_i18n::t;
use chiaki_xbox::{Consola, Encendido, Error, Esperando};
use gpui::{
    div, px, AnyElement, AsyncApp, Context, FocusHandle, FontWeight, InteractiveElement as _,
    IntoElement as _, ParentElement as _, StatefulInteractiveElement as _, Styled, WeakEntity,
};

use crate::app::{AppShell, Route};
use crate::backend::HostId;
use crate::components::{StatusBadge, StatusKind, ToastData, ToastKind};
use crate::consola::TipoConsola;
use crate::pages::settings::xbox as ajustes;
use crate::theme;

/// Cada cuánto se vuelve a pedir la lista (cada pedido refresca la cuenta con Microsoft).
const VIGENCIA: Duration = Duration::from_secs(120);

struct Cache {
    lista: Vec<Consola>,
    pedido: Option<Instant>,
    cargando: bool,
}

static CACHE: Mutex<Cache> = Mutex::new(Cache {
    lista: Vec::new(),
    pedido: None,
    cargando: false,
});

/// La Xbox que se está encendiendo (`serverId` y nombre): la tarjeta dice «Encendiendo…» y no
/// se pide dos veces.
static ENCENDIENDO: Mutex<Option<(String, String)>> = Mutex::new(None);

pub(crate) fn encendiendo(id: &str) -> bool {
    ENCENDIENDO
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .is_some_and(|(i, _)| i == id)
}

/// Olvida la lista (al iniciar o cerrar sesión): la próxima vez se pide de nuevo.
pub(crate) fn olvidar() {
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    c.lista.clear();
    c.pedido = None;
}

/// Las Xbox de la cuenta (la última lista conocida). Si está vieja, pide otra en el fondo y
/// redibuja al llegar. Sin sesión de Xbox, ninguna.
pub(crate) fn consolas(cx: &mut Context<AppShell>) -> Vec<Consola> {
    if !ajustes::conectado() {
        return Vec::new();
    }
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if !c.cargando && c.pedido.is_none_or(|t| t.elapsed() > VIGENCIA) {
        c.cargando = true;
        cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
            let resultado = cx
                .background_executor()
                .spawn(async { ajustes::consolas_de_la_cuenta() })
                .await;
            {
                let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
                c.cargando = false;
                c.pedido = Some(Instant::now());
                match resultado {
                    Ok(lista) => c.lista = lista,
                    Err(e) => {
                        tracing::warn!("xbox: console list for Home failed: {e}");
                        if matches!(e, Error::Vencido | Error::SinCuenta) {
                            c.lista.clear();
                        }
                    }
                }
            }
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }
    c.lista.clone()
}

/// Series X/S o One (One, One S, One X y lo que no se conozca).
pub(crate) fn tipo(c: &Consola) -> TipoConsola {
    if c.tipo.starts_with("XboxSeries") {
        TipoConsola::XboxSeries
    } else {
        TipoConsola::XboxOne
    }
}

/// Encendida = lista, en suspensión = en reposo (la sesión la despierta), si no, sin conexión.
pub(crate) fn estado(c: &Consola) -> (StatusKind, &'static str) {
    match c.estado {
        Encendido::Encendida => (StatusKind::Ready, t!("common.status.ready")),
        Encendido::Reposo => (StatusKind::Standby, t!("common.status.standby")),
        Encendido::Apagada | Encendido::Otro(_) => {
            (StatusKind::Offline, t!("common.status.offline"))
        }
    }
}

/// Abre el stream (en reposo, la sesión la despierta); si está apagada, primero la enciende.
pub(crate) fn jugar(shell: &mut AppShell, c: &Consola, cx: &mut Context<AppShell>) {
    if estado(c).0 == StatusKind::Offline {
        encender_y_jugar(shell, c, cx);
        return;
    }
    tracing::info!("xbox: opening the stream from Home ({})", c.modelo());
    abrir(shell, &c.id, &c.nombre, cx);
}

fn abrir(shell: &mut AppShell, id: &str, nombre: &str, cx: &mut Context<AppShell>) {
    shell.navigate(
        Route::Stream(HostId::Xbox {
            id: id.to_owned(),
            nombre: nombre.to_owned(),
        }),
        cx,
    );
}

/// Enciende por internet una Xbox apagada (como la app de Xbox), espera hasta que Remote Play
/// la vea lista y abre el stream si se sigue en Inicio. Sin modo «Suspensión» no despierta: lo
/// explica el aviso del final.
fn encender_y_jugar(shell: &mut AppShell, c: &Consola, cx: &mut Context<AppShell>) {
    {
        let mut e = ENCENDIENDO.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, nombre)) = e.as_ref() {
            // Ya hay una encendiéndose: se recuerda cuál.
            let aviso = t!("home.xbox_waking_toast", name = nombre);
            drop(e);
            shell.push_toast(
                ToastData::new(ToastKind::Info, t!("settings.extras.section_xbox")).message(aviso),
                cx,
            );
            return;
        }
        *e = Some((c.id.clone(), c.nombre.clone()));
    }
    tracing::info!("xbox: turning the console on from Home ({})", c.modelo());
    shell.push_toast(
        ToastData::new(ToastKind::Info, t!("settings.extras.section_xbox"))
            .message(t!("home.xbox_waking_toast", name = c.nombre)),
        cx,
    );
    cx.notify();
    let (id, nombre) = (c.id.clone(), c.nombre.clone());
    cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
        let resultado = {
            let id = id.clone();
            cx.background_executor()
                .spawn(async move { crate::backend::xbox::encender(&id, &|| false) })
                .await
        };
        *ENCENDIENDO.lock().unwrap_or_else(|e| e.into_inner()) = None;
        // La lista vieja dice «apagada».
        olvidar();
        let _ = this.update(cx, |shell, cx| {
            match resultado {
                Ok(()) if shell.route == Route::Home => abrir(shell, &id, &nombre, cx),
                Ok(()) => shell.push_toast(
                    ToastData::new(ToastKind::Success, t!("settings.extras.section_xbox"))
                        .message(t!("home.xbox_ready", name = nombre))
                        .timeout(Duration::from_secs(10)),
                    cx,
                ),
                Err(e) if no_desperto(&e) => shell.push_toast(
                    ToastData::new(ToastKind::Warn, t!("settings.extras.section_xbox"))
                        .message(t!("home.xbox_off", name = nombre))
                        .timeout(Duration::from_secs(12)),
                    cx,
                ),
                Err(e) => {
                    if matches!(e, Error::Vencido | Error::SinCuenta) {
                        ajustes::cuenta_vencida();
                    }
                    ajustes::avisar_error(shell, cx, &e);
                }
            }
            cx.notify();
        });
    })
    .detach();
}

/// La orden llegó al servidor pero la consola no despertó: apagada del todo (modo «Ahorro de
/// energía») o sin red. El aviso explica el modo «Suspensión».
fn no_desperto(e: &Error) -> bool {
    match e {
        Error::Espera(Esperando::Encendido) => true,
        Error::Energia(codigo) => codigo == "OffConsoleError",
        _ => false,
    }
}

/// Tarjeta de una Xbox, con el mismo tamaño y estilo que las de PlayStation (`console_tile`):
/// dibujo, estado, modelo, nombre y conexión. Clic o Enter abre el stream.
// Extra (rediseño): Inicio ya muestra las Xbox en su fila (`crate::dispositivos`); esta tarjeta
// queda para quien la quiera usar en otra pantalla.
#[allow(dead_code)]
pub(crate) fn tarjeta(
    i: usize,
    c: &Consola,
    focus: FocusHandle,
    cx: &mut Context<AppShell>,
) -> AnyElement {
    let tipo = tipo(c);
    let (kind, etiqueta) = if encendiendo(&c.id) {
        (StatusKind::Standby, t!("home.xbox_waking"))
    } else {
        estado(c)
    };
    let mut detalle = c.modelo().to_owned();
    if c.wifi {
        detalle.push_str(" · ");
        detalle.push_str(t!("settings.extras.xbox_wifi"));
    }
    let consola = c.clone();
    div()
        .w(px(290.0))
        .h(px(150.0))
        .flex_none()
        .child(
            div()
                .id(("xbox-tile", i))
                .flex()
                .items_center()
                .gap(px(theme::SP_4))
                .size_full()
                .p(px(theme::SP_4))
                .rounded(px(theme::RADIUS_LG))
                .bg(theme::surface())
                .border_1()
                .border_color(theme::HAIRLINE)
                .cursor_pointer()
                .hover(|s| s.bg(theme::surface2()))
                .track_focus(&focus)
                .focus(|s| s.border_2().border_color(theme::accent()))
                .on_click(cx.listener(move |shell, _ev, _window, cx| jugar(shell, &consola, cx)))
                .child(crate::consola::ilustracion_consola(tipo, 78.0, 112.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .gap_1()
                                .child(StatusBadge::new(kind).label(etiqueta))
                                .child(crate::consola::insignia_consola(tipo)),
                        )
                        .child(
                            div()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_size(px(theme::SIZE_HEADLINE))
                                .font_weight(FontWeight(theme::WEIGHT_HEADLINE))
                                .text_color(theme::text_primary())
                                .child(c.nombre.clone()),
                        )
                        .child(
                            div()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_size(px(theme::SIZE_CAPTION))
                                .text_color(theme::text_secondary())
                                .child(detalle),
                        ),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn consola(tipo: &str, estado: Encendido) -> Consola {
        Consola {
            nombre: "Sala".into(),
            id: "F4000000000000".into(),
            estado,
            tipo: tipo.into(),
            wifi: false,
        }
    }

    #[test]
    fn modelo_y_estado() {
        assert_eq!(
            tipo(&consola("XboxSeriesS", Encendido::Encendida)),
            TipoConsola::XboxSeries
        );
        assert_eq!(
            tipo(&consola("XboxOneX", Encendido::Encendida)),
            TipoConsola::XboxOne
        );
        assert_eq!(
            tipo(&consola("Desconocida", Encendido::Encendida)),
            TipoConsola::XboxOne
        );
        assert_eq!(
            estado(&consola("XboxOne", Encendido::Encendida)).0,
            StatusKind::Ready
        );
        assert_eq!(
            estado(&consola("XboxOne", Encendido::Reposo)).0,
            StatusKind::Standby
        );
        assert_eq!(
            estado(&consola("XboxOne", Encendido::Apagada)).0,
            StatusKind::Offline
        );
        assert_eq!(
            estado(&consola("XboxOne", Encendido::Otro("x".into()))).0,
            StatusKind::Offline
        );
    }

    #[test]
    fn encendiendo_y_por_que_no_desperto() {
        assert!(!encendiendo("F4000000000000"));
        *ENCENDIENDO.lock().unwrap() = Some(("F4000000000000".into(), "Sala".into()));
        assert!(encendiendo("F4000000000000"));
        assert!(!encendiendo("F4000000000001"));
        *ENCENDIENDO.lock().unwrap() = None;

        assert!(no_desperto(&Error::Espera(Esperando::Encendido)));
        assert!(no_desperto(&Error::Energia("OffConsoleError".into())));
        assert!(!no_desperto(&Error::Energia(
            "RemoteManagementDisabled".into()
        )));
        assert!(!no_desperto(&Error::Vencido));
    }
}
