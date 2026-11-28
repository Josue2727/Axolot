//! Extra: Xbox Remote Play (en pruebas), en Ajustes → Extras.
//!
//! Fase 1: iniciar sesión con la cuenta Microsoft (código de dispositivo en microsoft.com/link)
//! y ver las consolas. Fase 2: «Jugar» abre la ventana de stream con la consola (video y
//! audio). Fase 3: el mando, con vibración. Todo lo de red está en `chiaki-xbox` y
//! `backend::xbox`; aquí solo los botones y los avisos. Los pedidos corren en el ejecutor de
//! fondo de gpui.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use chiaki_i18n::t;
use chiaki_xbox::{cuenta, guardado, Consola, CuentaGuardada, Encendido, Error, Sondeo};
use gpui::{AsyncApp, Context, WeakEntity};

use super::{action_row, info_row, Section};
use crate::app::AppShell;
use crate::components::{ToastData, ToastKind};
use crate::pages::inicio_xbox;

/// Cada inicio de sesión nuevo sube el número: el anterior deja de sondear.
static INTENTO: AtomicU64 = AtomicU64::new(0);

/// Gamertag de la cuenta guardada: `None` sin leer todavía, `Some(None)` sin cuenta.
static GAMERTAG: Mutex<Option<Option<String>>> = Mutex::new(None);

const ETIQUETAS: &str = "xbox remote play microsoft consola console series one gamertag \
                         iniciar sesion sign in cuenta account";

fn ruta() -> PathBuf {
    crate::backend::xbox::ruta_cuenta()
}

fn gamertag_guardado() -> Option<String> {
    let mut g = GAMERTAG.lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(|| guardado::cargar(&ruta()).ok().map(|c| c.gamertag))
        .clone()
}

fn recordar(gamertag: Option<String>) {
    *GAMERTAG.lock().unwrap_or_else(|e| e.into_inner()) = Some(gamertag);
    // Inicio vuelve a pedir las consolas de la cuenta nueva (o deja de mostrarlas).
    crate::pages::inicio_xbox::olvidar();
}

/// La cuenta venció en otro pedido (ya se borró del disco): Ajustes e Inicio dejan de
/// mostrarla.
pub(crate) fn cuenta_vencida() {
    recordar(None);
}

/// Se cambió de perfil, y cada uno tiene su cuenta: se vuelve a leer la del nuevo, Inicio
/// pide sus consolas y un inicio de sesión a medias se corta (si no, guardaría la cuenta en
/// el perfil nuevo).
pub(crate) fn al_cambiar_de_perfil() {
    INTENTO.fetch_add(1, Ordering::SeqCst);
    *GAMERTAG.lock().unwrap_or_else(|e| e.into_inner()) = None;
    crate::pages::inicio_xbox::olvidar();
}

/// Hay una cuenta de Xbox guardada.
pub(crate) fn conectado() -> bool {
    gamertag_guardado().is_some()
}

/// Extra (rediseño): el gamertag de la cuenta guardada, para «Agregar consola».
pub(crate) fn gamertag() -> Option<String> {
    gamertag_guardado()
}

pub(super) fn section() -> Section {
    let gamertag = gamertag_guardado();
    let conectado = gamertag.is_some();
    let mut xbox = Section::new(t!("settings.extras.section_xbox"));
    xbox.push(info_row(t!("settings.extras.xbox_intro"), ETIQUETAS));
    xbox.push(action_row(
        "xbox-login",
        t!("settings.extras.xbox_login"),
        Some(t!("settings.extras.xbox_login_desc")),
        ETIQUETAS,
        !conectado,
        t!("settings.extras.xbox_login_button"),
        false,
        iniciar_sesion,
    ));
    let titulo = match gamertag.as_deref() {
        Some(g) if !g.is_empty() => t!("settings.extras.xbox_signed_in", gamertag = g),
        _ => t!("settings.extras.xbox_signed_in_anon").to_owned(),
    };
    xbox.push(action_row(
        "xbox-consoles",
        &titulo,
        Some(t!("settings.extras.xbox_consoles_desc")),
        ETIQUETAS,
        conectado,
        t!("settings.extras.xbox_consoles_button"),
        false,
        ver_consolas,
    ));
    xbox.push(action_row(
        "xbox-play",
        t!("settings.extras.xbox_play"),
        Some(t!("settings.extras.xbox_play_desc")),
        ETIQUETAS,
        conectado,
        t!("settings.extras.xbox_play_button"),
        false,
        jugar,
    ));
    xbox.push(action_row(
        "xbox-logout",
        t!("settings.extras.xbox_logout"),
        Some(t!("settings.extras.xbox_logout_desc")),
        ETIQUETAS,
        conectado,
        t!("settings.extras.xbox_logout_button"),
        true,
        cerrar_sesion,
    ));
    xbox
}

/// Corre `f` (pedidos HTTP que bloquean) en el ejecutor de fondo.
async fn de_fondo<T: Send + 'static>(cx: &AsyncApp, f: impl FnOnce() -> T + Send + 'static) -> T {
    cx.background_executor().spawn(async move { f() }).await
}

pub(crate) fn iniciar_sesion(_shell: &mut AppShell, cx: &mut Context<AppShell>) {
    let mio = INTENTO.fetch_add(1, Ordering::SeqCst) + 1;
    cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
        let resultado = flujo_de_inicio(mio, &this, cx).await;
        let _ = this.update(cx, |shell, cx| {
            match resultado {
                Ok(Some(gamertag)) => {
                    tracing::info!("xbox: signed in");
                    shell.push_toast(
                        ToastData::new(ToastKind::Success, t!("settings.extras.section_xbox"))
                            .message(t!("settings.extras.xbox_login_ok", gamertag = gamertag)),
                        cx,
                    );
                }
                // Otro inicio de sesión tomó el relevo.
                Ok(None) => {}
                Err(e) => avisar_error(shell, cx, &e),
            }
            cx.notify();
        });
    })
    .detach();
}

/// Pide el código, abre microsoft.com/link con el código puesto y espera a que la persona lo
/// confirme. `Ok(None)` si mientras tanto empezó otro inicio de sesión.
async fn flujo_de_inicio(
    mio: u64,
    this: &WeakEntity<AppShell>,
    cx: &mut AsyncApp,
) -> Result<Option<String>, Error> {
    // La cuenta es del perfil donde se empezó (cambiar de perfil corta el intento, pero entre
    // la última mirada y el guardado puede pasar un pedido).
    let destino = ruta();
    let codigo = de_fondo(cx, cuenta::pedir_codigo).await?;
    let url = codigo.url_con_codigo();
    let user_code = codigo.user_code.clone();
    let dura = Duration::from_secs(codigo.expires_in.clamp(60, 1800));
    let vence = Instant::now() + dura;
    let mut aviso = None;
    let _ = this.update(cx, |shell, cx| {
        cx.open_url(&url);
        shell.push_toast(
            ToastData::new(ToastKind::Info, t!("settings.extras.xbox_code_title"))
                .message(t!("settings.extras.xbox_code_body", code = user_code))
                .timeout(dura),
            cx,
        );
        aviso = shell.toasts.last().map(|t| t.id);
    });

    let mut intervalo = Duration::from_secs(codigo.interval.clamp(1, 30));
    let resultado = loop {
        cx.background_executor().timer(intervalo).await;
        if INTENTO.load(Ordering::SeqCst) != mio {
            break Ok(None);
        }
        if Instant::now() >= vence {
            break Err(Error::Vencido);
        }
        let c = codigo.clone();
        match de_fondo(cx, move || cuenta::sondear(&c)).await {
            Ok(Sondeo::Listo(token)) => {
                let destino = destino.clone();
                break de_fondo(cx, move || guardar_cuenta(&destino, &token))
                    .await
                    .map(Some);
            }
            Ok(Sondeo::Esperar) => {}
            Ok(Sondeo::MasLento) => intervalo += Duration::from_secs(5),
            // Un corte de red momentáneo no cancela: se vuelve a preguntar.
            Err(Error::Red(e)) => tracing::warn!("xbox: network error while polling: {e}"),
            Err(e) => break Err(e),
        }
    };
    if let Some(id) = aviso {
        let _ = this.update(cx, |shell, cx| shell.dismiss_toast(id, cx));
    }
    resultado
}

/// Saca el gamertag y guarda la cuenta cifrada en `destino` (bloquea: va en el ejecutor de
/// fondo). Si mientras tanto se cambió de perfil, no se muestra en el nuevo.
fn guardar_cuenta(destino: &Path, token: &cuenta::TokenUsuario) -> Result<String, Error> {
    let gamertag = cuenta::gamertag_de(token)?;
    guardado::guardar(
        destino,
        &CuentaGuardada {
            refresh_token: token.refresh_token.clone(),
            gamertag: gamertag.clone(),
        },
    )?;
    if destino == ruta() {
        recordar(Some(gamertag.clone()));
    }
    Ok(gamertag)
}

pub(crate) fn ver_consolas(_shell: &mut AppShell, cx: &mut Context<AppShell>) {
    cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
        let resultado = de_fondo(cx, consolas_de_la_cuenta).await;
        let _ = this.update(cx, |shell, cx| {
            match resultado {
                Ok(lista) if lista.is_empty() => shell.push_toast(
                    ToastData::new(ToastKind::Warn, t!("settings.extras.section_xbox"))
                        .message(t!("settings.extras.xbox_no_consoles"))
                        .timeout(Duration::from_secs(12)),
                    cx,
                ),
                Ok(lista) => {
                    let lineas: Vec<String> = lista.iter().map(linea_de).collect();
                    shell.push_toast(
                        ToastData::new(
                            ToastKind::Success,
                            t!("settings.extras.xbox_consoles_title"),
                        )
                        .message(lineas.join("\n"))
                        .timeout(Duration::from_secs(12)),
                        cx,
                    );
                }
                Err(e) => avisar_error(shell, cx, &e),
            }
            cx.notify();
        });
    })
    .detach();
}

/// Refresca la cuenta (guardando el refresh token nuevo) y pide las consolas.
pub(crate) fn consolas_de_la_cuenta() -> Result<Vec<Consola>, Error> {
    let (stream, _) = match crate::backend::xbox::cuenta_lista() {
        Err(Error::Vencido) => {
            recordar(None);
            return Err(Error::Vencido);
        }
        otro => otro?,
    };
    chiaki_xbox::consolas(&stream)
}

/// Abre la ventana de stream con la primera consola encendida (o en espera) de la cuenta.
fn jugar(_shell: &mut AppShell, cx: &mut Context<AppShell>) {
    cx.spawn(async move |this: WeakEntity<AppShell>, cx: &mut AsyncApp| {
        let resultado = de_fondo(cx, consolas_de_la_cuenta).await;
        let _ = this.update(cx, |shell, cx| {
            match resultado.map(|lista| elegir(&lista).cloned()) {
                // Como la tarjeta de Inicio: si no está encendida, primero la orden de
                // encender (así se sabe si en realidad está apagada del todo).
                Ok(Some(c)) => inicio_xbox::jugar(shell, &c, cx),
                Ok(None) => shell.push_toast(
                    ToastData::new(ToastKind::Warn, t!("settings.extras.section_xbox"))
                        .message(t!("settings.extras.xbox_no_consoles"))
                        .timeout(Duration::from_secs(12)),
                    cx,
                ),
                Err(e) => avisar_error(shell, cx, &e),
            }
            cx.notify();
        });
    })
    .detach();
}

/// La primera encendida; si no, la primera en suspensión (salvo las que no respondieron a la
/// orden de encender); si no, la primera, que [`inicio_xbox::jugar`] intenta encender.
fn elegir(lista: &[Consola]) -> Option<&Consola> {
    elegir_con(lista, inicio_xbox::no_respondio)
}

fn elegir_con(lista: &[Consola], no_respondio: impl Fn(&str) -> bool) -> Option<&Consola> {
    lista
        .iter()
        .find(|c| c.estado == Encendido::Encendida)
        .or_else(|| {
            lista
                .iter()
                .find(|c| c.estado == Encendido::Reposo && !no_respondio(&c.id))
        })
        .or_else(|| lista.first())
}

fn linea_de(c: &Consola) -> String {
    let estado = match &c.estado {
        Encendido::Encendida => t!("settings.extras.xbox_state_on").to_owned(),
        // El servidor la da en reposo, pero no recibió la orden de encender: apagada del todo.
        Encendido::Reposo if !inicio_xbox::no_respondio(&c.id) => {
            t!("settings.extras.xbox_state_standby").to_owned()
        }
        Encendido::Reposo | Encendido::Apagada => t!("settings.extras.xbox_state_off").to_owned(),
        Encendido::Otro(s) => s.clone(),
    };
    let mut linea = format!("{} · {} · {estado}", c.nombre, c.modelo());
    if c.wifi {
        linea.push_str(" · ");
        linea.push_str(t!("settings.extras.xbox_wifi"));
    }
    linea
}

pub(crate) fn cerrar_sesion(shell: &mut AppShell, cx: &mut Context<AppShell>) {
    INTENTO.fetch_add(1, Ordering::SeqCst);
    match guardado::borrar(&ruta()) {
        Ok(()) => {
            recordar(None);
            tracing::info!("xbox: signed out");
            shell.push_toast(
                ToastData::new(ToastKind::Success, t!("settings.extras.section_xbox"))
                    .message(t!("settings.extras.xbox_logout_done")),
                cx,
            );
        }
        Err(e) => avisar_error(shell, cx, &e),
    }
    cx.notify();
}

pub(crate) fn avisar_error(shell: &mut AppShell, cx: &mut Context<AppShell>, e: &Error) {
    tracing::warn!("xbox: {e}");
    shell.push_toast(
        ToastData::new(ToastKind::Danger, t!("settings.extras.section_xbox"))
            .message(crate::backend::xbox::texto_de_error(e))
            .timeout(Duration::from_secs(12)),
        cx,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn consola(id: &str, estado: Encendido) -> Consola {
        Consola {
            nombre: id.into(),
            id: id.into(),
            estado,
            tipo: "XboxOne".into(),
            wifi: false,
        }
    }

    #[test]
    fn elige_la_que_mejor_se_puede_abrir() {
        let nadie = |_: &str| false;
        let apagada = consola("a", Encendido::Apagada);
        let reposo = consola("r", Encendido::Reposo);
        let encendida = consola("e", Encendido::Encendida);

        let lista = [apagada.clone(), reposo.clone(), encendida.clone()];
        assert_eq!(elegir_con(&lista, nadie).unwrap().id, "e");
        let lista = [apagada.clone(), reposo.clone()];
        assert_eq!(elegir_con(&lista, nadie).unwrap().id, "r");
        // La que no respondió a la orden de encender ya no gana por estar «en reposo».
        assert_eq!(elegir_con(&lista, |id: &str| id == "r").unwrap().id, "a");
        // Solo apagadas: la primera, que se intenta encender.
        assert_eq!(elegir_con(&[apagada], nadie).unwrap().id, "a");
        assert!(elegir_con(&[], nadie).is_none());
    }
}
