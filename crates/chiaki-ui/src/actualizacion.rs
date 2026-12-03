//! Extra: versiones nuevas. Una tarjeta en la barra lateral, arriba del botón del perfil, que
//! solo aparece cuando hay una versión más nueva (con el repositorio todavía privado, nunca).
//! Con «Actualizar automáticamente al abrir» (Ajustes, apagado de fábrica), al abrir se baja,
//! se comprueba y se instala sola, y Axolot se reinicia si no hay un stream.
//!
//! Lo de buscar, bajar y comprobar la huella está en `chiaki_plus::actualizar`.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use chiaki_i18n::t;
use chiaki_plus::actualizar::{self, Instalacion, Nueva};
use gpui::{
    div, prelude::FluentBuilder as _, px, relative, AnyElement, AsyncApp, Context, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, StatefulInteractiveElement as _,
    Styled, WeakEntity,
};

use crate::app::{AppShell, Route};
use crate::components::{ToastData, ToastKind};
use crate::{icons, theme};

/// Al abrir, se espera un poco: primero carga lo demás.
const AL_ABRIR: Duration = Duration::from_secs(4);
/// Con la app abierta, se vuelve a mirar cada tanto.
const CADA: Duration = Duration::from_secs(12 * 60 * 60);

/// En qué va la versión nueva.
#[derive(Debug, Clone, Default)]
pub enum Estado {
    /// No hay (o no se pudo mirar): no se muestra nada.
    #[default]
    Nada,
    Hay(Nueva),
    /// Bajando; el avance en milésimas.
    Bajando(Nueva, Arc<AtomicU32>),
    Instalando(Nueva),
    /// Instalada: falta reiniciar.
    Lista(Nueva),
    Fallo(Nueva),
}

impl Estado {
    fn ocupado(&self) -> bool {
        matches!(
            self,
            Estado::Bajando(..) | Estado::Instalando(_) | Estado::Lista(_)
        )
    }
}

fn en_stream(shell: &AppShell) -> bool {
    matches!(shell.route, Route::Stream(_))
}

/// Corre `f` (bloquea: pedidos HTTP, el instalador) en el ejecutor de fondo.
async fn de_fondo<T: Send + 'static>(cx: &AsyncApp, f: impl FnOnce() -> T + Send + 'static) -> T {
    cx.background_executor().spawn(async move { f() }).await
}

/// Al abrir la app: toma lo elegido en el instalador, borra lo bajado otras veces y mira si
/// hay una versión nueva (y después, cada tanto). En las pruebas no hace nada; con
/// `AXOLOT_SIN_ACTUALIZAR`, no busca.
pub(crate) fn al_abrir(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    // Extra: tampoco en las capturas de diseño (datos inventados).
    if cfg!(test) || crate::captura_ui::pedido().is_some() {
        return;
    }
    if let Some(si) = actualizar::tomar_eleccion_del_instalador() {
        tracing::info!("update: auto-update chosen in the installer: {si}");
        let mut s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        s.set_plus_actualizar_al_abrir(si);
        if let Err(e) = s.save() {
            tracing::warn!("update: could not save the installer choice: {e}");
        }
    }
    if std::env::var_os("AXOLOT_SIN_ACTUALIZAR").is_some() {
        return;
    }
    cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
        cx.background_executor().timer(AL_ABRIR).await;
        de_fondo(cx, actualizar::limpiar).await;
        let mut primera = true;
        loop {
            let r = de_fondo(cx, actualizar::buscar).await;
            let sigue = this
                .update(cx, |shell, cx| encontrada(shell, r, primera, false, cx))
                .is_ok();
            if !sigue {
                break;
            }
            primera = false;
            cx.background_executor().timer(CADA).await;
        }
    })
    .detach();
}

/// «Buscar ahora» (Ajustes): lo mismo, con un aviso del resultado.
pub(crate) fn buscar_ahora(_shell: &mut AppShell, cx: &mut Context<AppShell>) {
    cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
        let r = de_fondo(cx, actualizar::buscar).await;
        let _ = this.update(cx, |shell, cx| encontrada(shell, r, false, true, cx));
    })
    .detach();
}

/// El resultado de buscar. `al_abrir`: la primera vez, cuando vale actualizar sola. `avisar`:
/// con un aviso también si no hay nada o no se pudo.
fn encontrada(
    shell: &mut AppShell,
    r: Result<Option<Nueva>, actualizar::Error>,
    al_abrir: bool,
    avisar: bool,
    cx: &mut Context<AppShell>,
) {
    match r {
        Ok(Some(n)) => {
            tracing::info!("update: version {} is available", n.version);
            if avisar {
                shell.push_toast(
                    ToastData::new(ToastKind::Info, t!("actualizar.hay", version = n.version))
                        .message(t!("actualizar.toast_hay_desc")),
                    cx,
                );
            }
            // Si ya se está poniendo una, no se pisa.
            if shell.actualizacion.ocupado() {
                return;
            }
            let sola = al_abrir
                && n.instalador.is_some()
                && actualizar::instalacion().en_silencio()
                && shell
                    .backend
                    .settings()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .plus_actualizar_al_abrir();
            shell.actualizacion = Estado::Hay(n);
            if sola {
                empezar(shell, true, cx);
            }
            cx.notify();
        }
        Ok(None) => {
            tracing::debug!("update: no newer version");
            if avisar {
                shell.push_toast(
                    ToastData::new(ToastKind::Success, t!("actualizar.toast_al_dia")).message(
                        t!("actualizar.toast_al_dia_desc", version = actualizar::version_actual()),
                    ),
                    cx,
                );
            }
        }
        Err(e) => {
            tracing::info!("update: could not check for a new version: {e}");
            if avisar {
                shell.push_toast(
                    ToastData::new(ToastKind::Warn, t!("actualizar.toast_no_se_pudo"))
                        .message(t!("actualizar.toast_no_se_pudo_desc")),
                    cx,
                );
            }
        }
    }
}

/// Pone la versión nueva (clic en la tarjeta, o sola al abrir con `sola`). Una copia portátil o
/// una versión sin instalador: se abre su página.
pub(crate) fn empezar(shell: &mut AppShell, sola: bool, cx: &mut Context<AppShell>) {
    let (Estado::Hay(n) | Estado::Fallo(n)) = &shell.actualizacion else {
        return;
    };
    let n = n.clone();
    let modo = actualizar::instalacion();
    // Extra (plus): primero la actualización liviana, si la versión la trae (ver
    // `actualizar::a_probar`).
    let candidatos = actualizar::a_probar(&n, modo);
    if candidatos.is_empty() {
        cx.open_url(&n.pagina);
        return;
    }
    if sola {
        shell.push_toast(
            ToastData::new(ToastKind::Info, t!("actualizar.toast_sola", version = n.version))
                .message(t!("actualizar.toast_sola_desc")),
            cx,
        );
    }
    let avance = Arc::new(AtomicU32::new(0));
    shell.actualizacion = Estado::Bajando(n.clone(), avance.clone());
    cx.notify();

    // Redibuja el avance mientras baja (y mientras instala: si la liviana no sirve, se baja el
    // completo después).
    cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| loop {
        cx.background_executor().timer(Duration::from_millis(250)).await;
        let sigue = this
            .update(cx, |shell, cx| {
                let b = matches!(shell.actualizacion, Estado::Bajando(..) | Estado::Instalando(_));
                if b {
                    cx.notify();
                }
                b
            })
            .unwrap_or(false);
        if !sigue {
            break;
        }
    })
    .detach();

    cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
        let mut candidatos = candidatos.into_iter().peekable();
        while let Some(inst) = candidatos.next() {
            let nombre = inst.nombre.clone();
            let a = avance.clone();
            a.store(0, Ordering::Relaxed);
            let bajada = de_fondo(cx, move || {
                actualizar::descargar(&inst, &|hecho, total| {
                    if let Some(m) = hecho.saturating_mul(1000).checked_div(total) {
                        a.store(m.min(1000) as u32, Ordering::Relaxed);
                    }
                })
            })
            .await;
            let ruta = match bajada {
                Ok(r) => r,
                Err(e) => {
                    let _ = this.update(cx, |shell, cx| fallo(shell, &n, &e, cx));
                    return;
                }
            };
            if modo == Instalacion::Todos {
                // Para todos: el instalador con su ventana pide el permiso de administrador.
                let r = actualizar::abrir_instalador(&ruta);
                let _ = this.update(cx, |shell, cx| match r {
                    Ok(()) => {
                        shell.actualizacion = Estado::Hay(n.clone());
                        shell.push_toast(
                            ToastData::new(ToastKind::Info, t!("actualizar.toast_admin"))
                                .message(t!("actualizar.toast_admin_desc")),
                            cx,
                        );
                        cx.notify();
                    }
                    Err(e) => fallo(shell, &n, &e, cx),
                });
                return;
            }
            let _ = this.update(cx, |shell, cx| {
                shell.actualizacion = Estado::Instalando(n.clone());
                cx.notify();
            });
            let r = de_fondo(cx, move || actualizar::instalar_en_silencio(&ruta)).await;
            if matches!(r, Err(actualizar::Error::Instalador(actualizar::LIGERO_NO_SIRVE)))
                && candidatos.peek().is_some()
            {
                // Extra (plus): la liviana no tocó nada; con el instalador completo.
                tracing::info!(
                    "update: {nombre} does not fit this installation, getting the full installer"
                );
                let _ = this.update(cx, |shell, cx| {
                    shell.actualizacion = Estado::Bajando(n.clone(), avance.clone());
                    cx.notify();
                });
                continue;
            }
            let _ = this.update(cx, |shell, cx| match r {
                Ok(()) => {
                    tracing::info!("update: version {} installed with {nombre}", n.version);
                    shell.actualizacion = Estado::Lista(n.clone());
                    if sola && !en_stream(shell) {
                        reiniciar(shell, cx);
                    } else {
                        shell.push_toast(
                            ToastData::new(
                                ToastKind::Success,
                                t!("actualizar.toast_lista", version = n.version),
                            )
                            .message(t!("actualizar.toast_lista_desc")),
                            cx,
                        );
                    }
                    cx.notify();
                }
                Err(e) => fallo(shell, &n, &e, cx),
            });
            return;
        }
    })
    .detach();
}

fn fallo(shell: &mut AppShell, n: &Nueva, e: &actualizar::Error, cx: &mut Context<AppShell>) {
    tracing::warn!("update: version {} was not installed: {e}", n.version);
    shell.actualizacion = Estado::Fallo(n.clone());
    let desc = if matches!(e, actualizar::Error::Huella(_)) {
        t!("actualizar.toast_huella_desc")
    } else {
        t!("actualizar.toast_fallo_desc")
    };
    shell.push_toast(
        ToastData::new(ToastKind::Danger, t!("actualizar.fallo")).message(desc),
        cx,
    );
    cx.notify();
}

/// Abre la versión nueva y cierra esta.
fn reiniciar(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    match actualizar::reabrir() {
        Ok(()) => cx.quit(),
        Err(e) => {
            tracing::warn!("update: could not restart Axolot: {e}");
            shell.push_toast(
                ToastData::new(ToastKind::Warn, t!("actualizar.toast_reiniciar_fallo"))
                    .message(t!("actualizar.toast_reiniciar_fallo_desc")),
                cx,
            );
        }
    }
}

/// Lo que dice la tarjeta: título, la línea de abajo y si se puede tocar.
fn textos(estado: &Estado) -> Option<(String, String, bool)> {
    Some(match estado {
        Estado::Nada => return None,
        Estado::Hay(n) => {
            let abajo = match (n.instalador.is_some(), actualizar::instalacion()) {
                (true, Instalacion::Usuario) => t!("actualizar.hay_actualizar"),
                (true, Instalacion::Todos) => t!("actualizar.hay_permiso"),
                _ => t!("actualizar.hay_ver"),
            };
            (t!("actualizar.hay", version = n.version), abajo.to_owned(), true)
        }
        Estado::Bajando(n, a) => (
            t!("actualizar.bajando", version = n.version),
            format!("{} %", a.load(Ordering::Relaxed) / 10),
            false,
        ),
        Estado::Instalando(n) => (
            t!("actualizar.instalando", version = n.version),
            t!("actualizar.instalando_desc").to_owned(),
            false,
        ),
        Estado::Lista(n) => (
            t!("actualizar.lista", version = n.version),
            t!("actualizar.reiniciar").to_owned(),
            true,
        ),
        Estado::Fallo(_) => (
            t!("actualizar.fallo").to_owned(),
            t!("actualizar.reintentar").to_owned(),
            true,
        ),
    })
}

/// La tarjeta de la barra lateral (arriba del perfil). `None` si no hay versión nueva.
pub(crate) fn tarjeta(shell: &AppShell, cx: &mut Context<AppShell>) -> Option<AnyElement> {
    let (titulo, abajo, se_toca) = textos(&shell.actualizacion)?;
    let avance = match &shell.actualizacion {
        Estado::Bajando(_, a) => Some(a.load(Ordering::Relaxed) as f32 / 1000.0),
        _ => None,
    };
    let fallo = matches!(shell.actualizacion, Estado::Fallo(_));
    let icono = match shell.actualizacion {
        Estado::Lista(_) | Estado::Fallo(_) => icons::paths::REFRESH,
        _ => icons::paths::ARROW_DOWN,
    };
    let tarjeta = div()
        .id("barra-actualizacion")
        .flex()
        .flex_col()
        .gap(px(6.0))
        .w_full()
        .px(px(10.0))
        .py(px(8.0))
        .mb(px(theme::SP_2))
        .rounded(px(12.0))
        .border_1()
        .border_color(if fallo { theme::danger() } else { theme::accent() })
        .bg(theme::surface())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(icons::icon(
                    icono,
                    18.0,
                    if fallo { theme::danger() } else { theme::accent_soft() },
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .font_weight(FontWeight(600.0))
                                .text_color(theme::text_primary())
                                .child(titulo),
                        )
                        .child(
                            div()
                                .text_size(px(theme::SIZE_CAPTION))
                                .text_color(theme::text_secondary())
                                .child(abajo),
                        ),
                ),
        )
        .when_some(avance, |d, f| {
            d.child(
                div()
                    .w_full()
                    .h(px(4.0))
                    .rounded(px(2.0))
                    .bg(theme::surface2())
                    .child(div().h_full().rounded(px(2.0)).w(relative(f)).bg(theme::accent())),
            )
        })
        // Extra: what the new version brings (its release notes on the docs site).
        .when_some(
            match &shell.actualizacion {
                Estado::Hay(n) => Some(crate::novedades::enlace(Some(&n.version))),
                _ => None,
            },
            |d, url| {
                d.child(
                    div()
                        .id("barra-actualizacion-novedades")
                        .text_size(px(theme::SIZE_CAPTION))
                        .text_color(theme::accent_soft())
                        .cursor_pointer()
                        .hover(|s| s.text_color(theme::accent()))
                        .child(t!("novedades.ver"))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            cx.open_url(&url);
                        }),
                )
            },
        );
    let tarjeta = if se_toca {
        tarjeta
            .cursor_pointer()
            .tab_index(0)
            .hover(|s| s.bg(theme::surface2()))
            .focus(|s| theme::con_foco(s, theme::accent()))
            .on_click(cx.listener(|shell, _, _, cx| {
                if matches!(shell.actualizacion, Estado::Lista(_)) {
                    reiniciar(shell, cx);
                } else {
                    empezar(shell, false, cx);
                }
            }))
    } else {
        tarjeta
    };
    Some(tarjeta.into_any_element())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn nueva(con_instalador: bool) -> Nueva {
        Nueva {
            version: "9.9.0".into(),
            pagina: "https://github.com/Josue2727/Axolot/releases/tag/v9.9.0".into(),
            instalador: con_instalador.then(|| actualizar::Instalador {
                nombre: "axolot-setup-9.9.0.exe".into(),
                url: "https://github.com/Josue2727/Axolot/releases/download/v9.9.0/axolot-setup-9.9.0.exe".into(),
                tam: 1,
                sha256: None,
                sumas: None,
            }),
            ligero: None,
        }
    }

    #[test]
    fn sin_version_nueva_no_hay_tarjeta() {
        assert!(textos(&Estado::Nada).is_none());
    }

    #[test]
    fn lo_que_dice_la_tarjeta() {
        let (titulo, _, se_toca) = textos(&Estado::Hay(nueva(true))).unwrap();
        assert!(titulo.contains("9.9.0"));
        assert!(se_toca);
        let a = Arc::new(AtomicU32::new(425));
        let (_, abajo, se_toca) = textos(&Estado::Bajando(nueva(true), a)).unwrap();
        assert_eq!(abajo, "42 %");
        assert!(!se_toca);
        assert!(!textos(&Estado::Instalando(nueva(true))).unwrap().2);
        assert!(textos(&Estado::Lista(nueva(true))).unwrap().2);
        assert!(textos(&Estado::Fallo(nueva(true))).unwrap().2);
        // Sin instalador (o en una copia portátil): ver la página.
        let (_, abajo, _) = textos(&Estado::Hay(nueva(false))).unwrap();
        assert_eq!(abajo, t!("actualizar.hay_ver"));
    }

    #[test]
    fn ocupado() {
        assert!(!Estado::Nada.ocupado());
        assert!(!Estado::Hay(nueva(true)).ocupado());
        assert!(!Estado::Fallo(nueva(true)).ocupado());
        assert!(Estado::Instalando(nueva(true)).ocupado());
        assert!(Estado::Lista(nueva(true)).ocupado());
    }
}
