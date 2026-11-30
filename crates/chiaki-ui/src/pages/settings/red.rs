//! Extra de Axolot: «Probar la red para jugar fuera de casa» (Ajustes › Stream, sección de
//! NAT). La prueba está en [`chiaki_remote::red`]; aquí, el botón y el resultado.

use chiaki_i18n::t;
use chiaki_remote::red::{Consejo, Diagnostico, Nat, OtroNat, Veredicto};
use gpui::{
    div, prelude::FluentBuilder as _, px, App, AsyncApp, Context, Global, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Styled as _,
};

use crate::app::AppShell;
use crate::theme;

use super::{action_row, custom_row, SRow};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Estado {
    Nada,
    Probando,
    Listo(Diagnostico),
}

/// Una sola prueba a la vez, y el último resultado mientras la app siga abierta.
pub(crate) struct EstadoRed(pub(crate) Estado);

impl Global for EstadoRed {}

fn estado(cx: &App) -> Estado {
    cx.try_global::<EstadoRed>().map_or(Estado::Nada, |e| e.0)
}

/// Las filas: el botón y, si ya se probó, el resultado.
pub(crate) fn filas(adivinar_puertos: bool, cx: &App) -> Vec<SRow> {
    let e = estado(cx);
    let mut filas = vec![action_row(
        "red-probar",
        t!("red.probar"),
        Some(t!("red.probar_desc")),
        "red network nat upnp cgnat internet lejos fuera casa remote away test prueba",
        true,
        if e == Estado::Probando {
            t!("red.probando")
        } else {
            t!("red.boton")
        },
        false,
        empezar,
    )];
    if let Estado::Listo(d) = e {
        filas.push(resultado(&d, adivinar_puertos));
    }
    filas
}

fn empezar(_shell: &mut AppShell, cx: &mut Context<AppShell>) {
    if estado(cx) == Estado::Probando {
        return;
    }
    cx.set_global(EstadoRed(Estado::Probando));
    cx.notify();
    cx.spawn(async move |this, cx: &mut AsyncApp| {
        let d = cx
            .background_executor()
            .spawn(async move { chiaki_remote::red::probar() })
            .await;
        let _ = this.update(cx, |_, cx| {
            cx.set_global(EstadoRed(Estado::Listo(d)));
            cx.notify();
        });
    })
    .detach();
}

fn texto_nat(n: Nat) -> &'static str {
    match n {
        Nat::SinNat => t!("red.nat_sin_nat"),
        Nat::Abierto => t!("red.nat_abierto"),
        Nat::Predecible => t!("red.nat_predecible"),
        Nat::Estricto => t!("red.nat_estricto"),
        Nat::Desconocido => t!("red.nat_desconocido"),
        Nat::SinRespuesta => t!("red.nat_sin_respuesta"),
    }
}

fn texto_consejo(c: Consejo) -> String {
    match c {
        Consejo::SinInternet => t!("red.consejo_sin_internet").to_owned(),
        Consejo::AdivinarPuertos => {
            t!("red.consejo_adivinar", ajuste = t!("settings.psn.port_guessing"))
        }
        Consejo::ActivarUpnp => t!("red.consejo_upnp").to_owned(),
        Consejo::Cgnat => t!("red.consejo_cgnat").to_owned(),
        Consejo::VpnDeMalla => t!("red.consejo_vpn").to_owned(),
    }
}

fn resultado(d: &Diagnostico, adivinar_puertos: bool) -> SRow {
    let (color, titulo) = match d.veredicto() {
        Veredicto::Bien => (theme::success(), t!("red.resultado_bien")),
        Veredicto::Regular => (theme::warn(), t!("red.resultado_regular")),
        Veredicto::Mal => (theme::danger(), t!("red.resultado_mal")),
    };
    let detalles = [
        t!("red.nat", estado = texto_nat(d.nat)),
        if d.upnp {
            t!("red.upnp_si").to_owned()
        } else {
            t!("red.upnp_no").to_owned()
        },
        match d.otro_nat {
            OtroNat::Si => t!("red.otro_nat_si"),
            OtroNat::No => t!("red.otro_nat_no"),
            OtroNat::Desconocido => t!("red.otro_nat_desconocido"),
        }
        .to_owned(),
    ];
    let consejos = d.consejos(adivinar_puertos);
    let pequeno = |texto: String| {
        div()
            .text_size(px(theme::SIZE_CAPTION))
            .text_color(theme::text_secondary())
            .child(texto)
    };
    let elemento = div()
        .debug_selector(|| "red-resultado".into())
        .flex()
        .flex_col()
        .gap(px(theme::SP_2))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().flex_none().size(px(10.0)).rounded_full().bg(color))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(theme::text_primary())
                        .child(titulo),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .children(detalles.into_iter().map(pequeno)),
        )
        .when(!consejos.is_empty(), |el| {
            el.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .children(consejos.into_iter().map(|c| {
                        div()
                            .flex()
                            .gap_2()
                            .text_color(theme::text_primary())
                            .child(div().flex_none().child("•"))
                            .child(div().flex_1().min_w_0().child(texto_consejo(c)))
                    })),
            )
        });
    custom_row(
        titulo,
        None,
        "red network nat upnp cgnat resultado result",
        true,
        elemento.into_any_element(),
    )
}
