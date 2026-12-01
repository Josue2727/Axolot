//! Extra: Xbox Remote Play en la ventana de stream (fase 2, en pruebas).
//!
//! `chiaki-xbox` abre la sesión con la consola y recibe su H.264 y su Opus por WebRTC. Acá se
//! los pasa a los mismos [`SessionCallbacks`] que usa la sesión de PlayStation, así el
//! decodificador, la ventana de GPU (Fluidez, VideoSR, HUD), el audio y las grabaciones
//! funcionan igual. El mando de la app se traduce al de Xbox ([`mando_de`]) y la vibración de
//! la consola vuelve como `SessionEvent::Rumble`. «Reposo» en el menú del stream corta el stream
//! y apaga la consola por internet ([`Reposo`]), y después mira si de verdad se durmió
//! ([`confirmar_reposo`]); Inicio la enciende con [`encender`]. El
//! micrófono usa la captura de la PS5 (Opus) y el stream lo manda por WebRTC.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use chiaki_core::audio::AudioHeader;
use chiaki_core::controller::{
    ControllerState, BUTTON_BOX, BUTTON_CROSS, BUTTON_DPAD_DOWN, BUTTON_DPAD_LEFT,
    BUTTON_DPAD_RIGHT, BUTTON_DPAD_UP, BUTTON_L1, BUTTON_L3, BUTTON_MOON, BUTTON_OPTIONS,
    BUTTON_PS, BUTTON_PYRAMID, BUTTON_R1, BUTTON_R3, BUTTON_SHARE, BUTTON_TOUCHPAD,
};
use chiaki_core::session::{QuitReason, SessionCallbacks, SessionEvent, VideoFrame};
use chiaki_i18n::t;
use chiaki_settings::app_paths;
use chiaki_xbox::energia::{self, Orden, TokenWeb};
use chiaki_xbox::mando::boton;
use chiaki_xbox::stream::{Etapa, Fin, Opciones, Receptor};
use chiaki_xbox::{
    cuenta, guardado, CuentaGuardada, Error, Esperando, Mando, Resumen, TokenStream, XErr,
};

use super::sessions::{ConnectRequest, MediaSettings, SessionShared};
use crate::components::ToastKind;

/// La cuenta cifrada del perfil abierto en `data/` (cada perfil tiene la suya, como la de PSN).
pub fn ruta_cuenta() -> PathBuf {
    ruta_cuenta_de(&crate::perfiles::actual())
}

/// La cuenta cifrada del perfil `perfil` (`""` = el principal).
pub fn ruta_cuenta_de(perfil: &str) -> PathBuf {
    app_paths::base_path().join(guardado::archivo_de(perfil))
}

/// Refresca la cuenta guardada con Microsoft (y guarda el refresh token nuevo). Con
/// [`Error::Vencido`] borra la cuenta: hay que iniciar sesión otra vez.
fn usuario_refrescado() -> Result<cuenta::TokenUsuario, Error> {
    let ruta = ruta_cuenta();
    let guardada = guardado::cargar(&ruta)?;
    let token = match cuenta::refrescar(&guardada.refresh_token) {
        Ok(t) => t,
        Err(Error::Vencido) => {
            let _ = guardado::borrar(&ruta);
            return Err(Error::Vencido);
        }
        Err(e) => return Err(e),
    };
    guardado::guardar(
        &ruta,
        &CuentaGuardada {
            refresh_token: token.refresh_token.clone(),
            gamertag: guardada.gamertag,
        },
    )?;
    Ok(token)
}

/// Refresca la cuenta guardada y pide el token de Remote Play. Devuelve también el refresh
/// token recién refrescado, que pide `/connect`.
pub fn cuenta_lista() -> Result<(TokenStream, String), Error> {
    let token = usuario_refrescado()?;
    let stream = cuenta::token_stream_de(&token)?;
    tracing::info!("xbox: Remote Play region {}", stream.region);
    Ok((stream, token.refresh_token))
}

/// Enciende la consola `id` por internet y espera a que Remote Play la vea lista (hasta 90 s).
/// Solo funciona con el modo de energía «Suspensión» y las funciones remotas activadas.
pub fn encender(id: &str, parar: &dyn Fn() -> bool) -> Result<(), Error> {
    let inicio = std::time::Instant::now();
    tracing::info!("xbox: turning the console on");
    let usuario = usuario_refrescado()?;
    let (web, stream) = energia::tokens_para_encender(&usuario)?;
    energia::encender(&web, &stream, id, parar)?;
    tracing::info!(
        "xbox: the console is on after {} ms",
        inicio.elapsed().as_millis()
    );
    Ok(())
}

/// Apaga la consola `id` por internet (con «Suspensión» queda en suspensión).
fn apagar(id: &str) -> Result<(), Error> {
    let usuario = usuario_refrescado()?;
    let web = TokenWeb::de_usuario(&usuario)?;
    energia::enviar(&web, id, Orden::Apagar).map(|_| ())
}

/// Lo más que espera la ventana del stream a que se apague la consola (sin red, cada pedido
/// tardaría hasta 15 s); después sigue sola y el aviso dice que no se pudo.
const APAGAR_ESPERA: Duration = Duration::from_secs(10);

fn apagar_a_tiempo(id: &str) -> Result<(), Error> {
    let (listo, resultado) = std::sync::mpsc::channel();
    let id = id.to_owned();
    std::thread::Builder::new()
        .name("xbox-power-off".into())
        .spawn(move || {
            let _ = listo.send(apagar(&id));
        })
        .map_err(|e| Error::Red(e.to_string()))?;
    resultado
        .recv_timeout(APAGAR_ESPERA)
        .unwrap_or_else(|_| Err(Error::Red("timed out".into())))
}

/// Después de la orden de «Reposo»: mira en segundo plano (hasta 90 s) si la consola se durmió
/// de verdad y avisa cómo quedó. Una Xbox One S aceptó la orden casi siempre y casi nunca se
/// durmió, sobre todo justo después de un stream. `token` es el del stream, si lo hubo.
fn confirmar_reposo(id: String, token: Option<TokenStream>) {
    let hilo = std::thread::Builder::new()
        .name("xbox-sleep-check".into())
        .spawn(move || {
            let token = match token.map_or_else(|| cuenta_lista().map(|(t, _)| t), Ok) {
                Ok(t) => t,
                Err(e) => {
                    tracing::warn!("xbox: can't check whether the console went to sleep: {e}");
                    return;
                }
            };
            match energia::esperar_reposo(&token, &id, &|| false) {
                Ok(true) => {
                    tracing::info!("xbox: the console is asleep");
                    crate::plus::avisar_como(ToastKind::Success, t!("stream.xbox.turned_off"), 6);
                }
                Ok(false) => {
                    crate::plus::avisar_como(ToastKind::Warn, t!("stream.xbox.still_on"), 15);
                }
                Err(e) => {
                    tracing::warn!("xbox: can't check whether the console went to sleep: {e}");
                }
            }
        });
    if let Err(e) = hilo {
        tracing::warn!("xbox: couldn't start the sleep check: {e}");
    }
}

/// «Reposo» del menú del stream con una Xbox: corta el stream y, al cerrarse la sesión, el
/// hilo del stream apaga la consola y avisa con el `Quit`.
pub(crate) struct Reposo {
    parar: Arc<AtomicBool>,
    pedido: AtomicBool,
}

impl Reposo {
    pub(crate) fn pedir(&self) {
        if !self.pedido.swap(true, Ordering::Relaxed) {
            tracing::info!("xbox: Sleep requested: the console turns off after the stream");
        }
        self.parar.store(true, Ordering::Relaxed);
    }

    fn pedido(&self) -> bool {
        self.pedido.load(Ordering::Relaxed)
    }
}

/// El idioma de Axolot como lo espera la consola durante la sesión. Extra: los idiomas nuevos
/// que la Xbox también tiene (chino tradicional, coreano, italiano, ruso, turco, polaco,
/// neerlandés, sueco, checo, húngaro y griego); los demás, en inglés.
pub fn idioma_de_la_consola() -> &'static str {
    match chiaki_i18n::actual().id {
        "es-419" => "es-MX",
        "pt-BR" => "pt-BR",
        "de" => "de-DE",
        "fr" => "fr-FR",
        "ja" => "ja-JP",
        "zh-CN" => "zh-CN",
        "zh-TW" => "zh-TW",
        "ko" => "ko-KR",
        "it" => "it-IT",
        "ru" => "ru-RU",
        "tr" => "tr-TR",
        "pl" => "pl-PL",
        "nl" => "nl-NL",
        "sv" => "sv-SE",
        "cs" => "cs-CZ",
        "hu" => "hu-HU",
        "el" => "el-GR",
        _ => "en-US",
    }
}

/// La consola manda H.264 hasta 1080p a 60 fps y sin HDR, pida lo que pida el perfil de PS5.
pub(crate) fn ajustar(
    connect_info: &mut chiaki_core::session::ConnectInfo,
    media: &mut MediaSettings,
) {
    let perfil = &mut connect_info.video_profile;
    perfil.width = 1920;
    perfil.height = 1080;
    perfil.max_fps = 60;
    perfil.codec = chiaki_core::Codec::H264;
    media.codec = chiaki_core::Codec::H264;
    media.max_fps = 60;
}

/// El pedido de conexión de una consola Xbox (su `serverId` y su nombre).
pub fn pedido(id: &str, nombre: &str) -> ConnectRequest {
    let mut pedido =
        ConnectRequest::from_address(nombre.to_owned(), true, super::sessions::LinkQuality::Local);
    pedido.host_id = super::events::HostId::Xbox {
        id: id.to_owned(),
        nombre: nombre.to_owned(),
    };
    pedido
}

/// Etapa guardada en `SessionShared::xbox_etapa` (0 = todavía nada).
pub fn etapa(codigo: u8) -> Option<Etapa> {
    match codigo {
        1 => Some(Etapa::Sesion),
        2 => Some(Etapa::Consola),
        3 => Some(Etapa::Negociando),
        4 => Some(Etapa::Conectando),
        5 => Some(Etapa::Transmitiendo),
        _ => None,
    }
}

fn codigo(e: Etapa) -> u8 {
    match e {
        Etapa::Sesion => 1,
        Etapa::Consola => 2,
        Etapa::Negociando => 3,
        Etapa::Conectando => 4,
        Etapa::Transmitiendo => 5,
    }
}

/// Arranca el stream en su hilo. Devuelve con qué pararlo (corta el stream, cierra la sesión
/// con la consola y espera al hilo); lo llama el hilo de cierre de la sesión.
pub(crate) fn arrancar(
    id: String,
    callbacks: Arc<dyn SessionCallbacks>,
    shared: Arc<SessionShared>,
) -> std::io::Result<Box<dyn FnOnce() + Send>> {
    let opciones = Opciones::nuevas(idioma_de_la_consola());
    let parar = Arc::clone(&opciones.parar);
    shared
        .xbox_etapa
        .store(codigo(Etapa::Sesion), Ordering::Relaxed);
    // `ActiveSession::request_idr` (menú o decodificador) pide el cuadro clave por acá.
    *shared.xbox_clave.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(Arc::clone(&opciones.cuadro_clave));
    // `ActiveSession::send_controller_state` deja acá el mando (ya traducido).
    *shared.xbox_mando.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(Arc::clone(&opciones.mando));
    // `ActiveSession::goto_bed` (menú «Reposo» o desconectar con «siempre reposo»).
    let reposo = Arc::new(Reposo {
        parar: Arc::clone(&opciones.parar),
        pedido: AtomicBool::new(false),
    });
    *shared.xbox_reposo.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::clone(&reposo));
    // `ActiveSession::send_mic_data` (la captura del micrófono, la misma que con PlayStation).
    *shared.xbox_mic.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(Arc::clone(&opciones.microfono));
    let hilo = std::thread::Builder::new()
        .name("xbox-stream".into())
        .spawn(move || {
            let mut puente = Puente {
                callbacks: Arc::clone(&callbacks),
                shared,
                audio: false,
            };
            let mut token_del_stream = None;
            let resultado = cuenta_lista().and_then(|(token, refresh)| {
                let r = chiaki_xbox::transmitir(&token, &refresh, &id, &opciones, &mut puente);
                token_del_stream = Some(token);
                r
            });
            let apagado = reposo.pedido().then(|| {
                let r = apagar_a_tiempo(&id);
                match &r {
                    Ok(()) => {
                        tracing::info!("xbox: sleep command accepted, checking that it sleeps");
                        confirmar_reposo(id.clone(), token_del_stream.take());
                    }
                    Err(e) => tracing::warn!("xbox: turning the console off failed: {e}"),
                }
                r
            });
            let salida = aviso_final(&resultado, apagado);
            if let Some((reason, reason_str)) = salida {
                callbacks.event(SessionEvent::Quit { reason, reason_str });
            }
        })?;
    Ok(Box::new(move || {
        parar.store(true, Ordering::Relaxed);
        let _ = hilo.join();
    }))
}

/// El `Quit` al terminar el hilo del stream; `None` si lo cortó la persona (el hilo de cierre
/// ya avisa). `apagado` es cómo salió apagar la consola, si se pidió «Reposo».
fn aviso_final(
    resultado: &Result<Resumen, Error>,
    apagado: Option<Result<(), Error>>,
) -> Option<(QuitReason, String)> {
    if let Err(e) = resultado {
        if !matches!(e, Error::Cancelado) {
            tracing::warn!("xbox: stream failed: {e}");
        }
    }
    match (apagado, resultado) {
        // Si se durmió de verdad lo dice después [`confirmar_reposo`].
        (Some(Ok(())), _) => Some((
            QuitReason::Stopped,
            t!("stream.xbox.sleep_requested").to_owned(),
        )),
        (Some(Err(e)), _) => Some((
            QuitReason::SessionRequestUnknown,
            t!("stream.xbox.turn_off_failed", error = texto_de_error(&e)),
        )),
        (None, Ok(r)) => match r.fin {
            Fin::Pedido => None,
            Fin::Consola => Some((
                QuitReason::StreamConnectionRemoteShutdown,
                t!("stream.xbox.closed_by_console").to_owned(),
            )),
            Fin::SinDatos => Some((
                QuitReason::StreamConnectionRemoteDisconnected,
                t!("stream.xbox.no_data").to_owned(),
            )),
        },
        (None, Err(Error::Cancelado)) => None,
        (None, Err(e)) => Some((QuitReason::SessionRequestUnknown, texto_de_error(e))),
    }
}

/// Botones de la app (PlayStation) y de la Xbox, por posición: ✕ = A, ○ = B, □ = X, △ = Y.
/// Create y el clic del panel táctil son Vista; Options es Menú y PS, el botón Xbox.
const BOTONES: [(u32, u16); 16] = [
    (BUTTON_CROSS, boton::A),
    (BUTTON_MOON, boton::B),
    (BUTTON_BOX, boton::X),
    (BUTTON_PYRAMID, boton::Y),
    (BUTTON_DPAD_UP, boton::ARRIBA),
    (BUTTON_DPAD_DOWN, boton::ABAJO),
    (BUTTON_DPAD_LEFT, boton::IZQUIERDA),
    (BUTTON_DPAD_RIGHT, boton::DERECHA),
    (BUTTON_L1, boton::LB),
    (BUTTON_R1, boton::RB),
    (BUTTON_L3, boton::L3),
    (BUTTON_R3, boton::R3),
    (BUTTON_OPTIONS, boton::MENU),
    (BUTTON_SHARE, boton::VIEW),
    (BUTTON_TOUCHPAD, boton::VIEW),
    (BUTTON_PS, boton::NEXUS),
];

/// Del estado del mando de la app al de la Xbox. En la app arriba es negativo y los gatillos
/// van de 0 a 255; la Xbox quiere arriba positivo y gatillos de 0 a 65535.
pub fn mando_de(s: &ControllerState) -> Mando {
    let botones = BOTONES
        .iter()
        .filter(|(ps, _)| s.buttons & ps != 0)
        .fold(0, |b, (_, xbox)| b | xbox);
    let gatillo = |v: u8| u16::from(v) * 257;
    Mando {
        botones,
        izq_x: s.left_x,
        izq_y: s.left_y.saturating_neg(),
        der_x: s.right_x,
        der_y: s.right_y.saturating_neg(),
        gatillo_izq: gatillo(s.l2_state),
        gatillo_der: gatillo(s.r2_state),
    }
}

/// Explicación de un error de Xbox para la persona (Ajustes, Inicio y el aviso al cortarse el
/// stream). Los detalles técnicos quedan en el log.
pub fn texto_de_error(e: &Error) -> String {
    match (e, e.xerr()) {
        (_, Some(XErr::SinPerfil)) => t!("settings.extras.xbox_err_no_profile").to_owned(),
        (_, Some(XErr::PaisNoDisponible)) => t!("settings.extras.xbox_err_country").to_owned(),
        (_, Some(XErr::VerificarEdad)) => t!("settings.extras.xbox_err_age").to_owned(),
        (_, Some(XErr::Infantil)) => t!("settings.extras.xbox_err_child").to_owned(),
        (Error::Vencido | Error::SinCuenta, _) => t!("settings.extras.xbox_err_expired").to_owned(),
        (Error::Rechazado, _) => t!("settings.extras.xbox_err_declined").to_owned(),
        (Error::Red(_), _) => t!("settings.extras.xbox_err_network", error = e),
        (Error::Sesion(motivo), _) => t!("stream.xbox.err_session", motivo = motivo),
        (Error::Espera(Esperando::Consola), _) => t!("stream.xbox.err_timeout").to_owned(),
        (Error::Espera(Esperando::RespuestaSdp | Esperando::CandidatosIce), _) => {
            t!("stream.xbox.err_no_answer").to_owned()
        }
        (Error::Espera(Esperando::ConexionWebRtc), _) => t!("stream.xbox.err_lan").to_owned(),
        (Error::Espera(Esperando::Video), _) => t!("stream.xbox.err_no_video").to_owned(),
        (Error::WebRtc(_), _) => t!("stream.xbox.err_connection", error = e),
        (e, _) if e.funciones_remotas_apagadas() => t!("stream.xbox.err_remote_off").to_owned(),
        (Error::Energia(codigo), _) => t!("stream.xbox.err_power", codigo = codigo),
        _ => t!("settings.extras.xbox_err_other", error = e),
    }
}

/// Lleva lo que manda la consola a los callbacks de la sesión.
struct Puente {
    callbacks: Arc<dyn SessionCallbacks>,
    shared: Arc<SessionShared>,
    audio: bool,
}

impl Receptor for Puente {
    fn video(&mut self, annexb: &[u8], _clave: bool) {
        self.callbacks.video_frame(VideoFrame {
            data: annexb,
            frames_lost: 0,
            frame_recovered: false,
        });
    }

    fn audio(&mut self, opus: &[u8]) {
        if !self.audio {
            self.audio = true;
            // Opus a 48 kHz estéreo; el búfer alcanza para el paquete más largo (120 ms).
            self.callbacks
                .event(SessionEvent::AudioStreamInfo(AudioHeader {
                    channels: 2,
                    bits: 16,
                    rate: 48_000,
                    frame_size: 5_760,
                    unknown: 0,
                }));
        }
        self.callbacks.audio_pcm(opus);
    }

    fn etapa(&mut self, e: Etapa) {
        self.shared.xbox_etapa.store(codigo(e), Ordering::Relaxed);
        if e == Etapa::Transmitiendo {
            self.callbacks.event(SessionEvent::Connected);
        }
    }

    fn reintentando(&mut self) {
        crate::plus::avisar_como(ToastKind::Info, t!("stream.xbox.retrying"), 10);
    }

    fn vibrar(&mut self, izquierdo: u8, derecho: u8) {
        // El mismo camino que la vibración de la PS5 (intensidad de Ajustes incluida).
        self.callbacks.event(SessionEvent::Rumble {
            unknown: 0,
            left: izquierdo,
            right: derecho,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traduce_el_mando() {
        let s = ControllerState {
            buttons: BUTTON_CROSS | BUTTON_PYRAMID | BUTTON_PS | BUTTON_TOUCHPAD | BUTTON_DPAD_LEFT,
            l2_state: 255,
            r2_state: 1,
            left_x: -100,
            left_y: -32768,
            right_x: 32767,
            right_y: 200,
            ..ControllerState::default()
        };
        let m = mando_de(&s);
        assert_eq!(
            m.botones,
            boton::A | boton::Y | boton::NEXUS | boton::VIEW | boton::IZQUIERDA
        );
        assert_eq!((m.gatillo_izq, m.gatillo_der), (65535, 257));
        // Arriba en la app es negativo; en la Xbox, positivo.
        assert_eq!((m.izq_x, m.izq_y), (-100, 32767));
        assert_eq!((m.der_x, m.der_y), (32767, -200));
        assert_eq!(mando_de(&ControllerState::default()), Mando::default());
    }

    #[test]
    fn etapas_ida_y_vuelta() {
        for e in [
            Etapa::Sesion,
            Etapa::Consola,
            Etapa::Negociando,
            Etapa::Conectando,
            Etapa::Transmitiendo,
        ] {
            assert_eq!(etapa(codigo(e)), Some(e));
        }
        assert_eq!(etapa(0), None);
    }

    #[test]
    fn el_aviso_final_dice_si_se_apago() {
        let pedido = Ok(Resumen::default());
        let consola = Ok(Resumen {
            fin: Fin::Consola,
            ..Resumen::default()
        });
        // La persona cortó: avisa el hilo de cierre.
        assert_eq!(aviso_final(&pedido, None), None);
        assert_eq!(aviso_final(&Err(Error::Cancelado), None), None);
        let (razon, texto) = aviso_final(&consola, None).unwrap();
        assert_eq!(razon, QuitReason::StreamConnectionRemoteShutdown);
        assert_eq!(texto, t!("stream.xbox.closed_by_console"));
        // «Reposo»: manda cómo salió apagarla, aunque el stream haya fallado. Que la orden
        // llegue no quiere decir que se durmió: eso lo avisa después `confirmar_reposo`.
        let (razon, texto) = aviso_final(&pedido, Some(Ok(()))).unwrap();
        assert!(!chiaki_core::session::quit_reason_is_error(razon));
        assert_eq!(texto, t!("stream.xbox.sleep_requested"));
        let fallo = Err(Error::Espera(Esperando::Video));
        let (razon, texto) = aviso_final(
            &fallo,
            Some(Err(Error::Energia("RemoteManagementDisabled".into()))),
        )
        .unwrap();
        assert!(chiaki_core::session::quit_reason_is_error(razon));
        assert!(texto.contains(t!("stream.xbox.err_remote_off")), "{texto}");
        // Sin «Reposo», el error del stream.
        let (_, texto) = aviso_final(&fallo, None).unwrap();
        assert_eq!(texto, t!("stream.xbox.err_no_video"));
    }

    #[test]
    fn cada_error_tiene_su_texto() {
        let casos = [
            (Error::Espera(Esperando::Consola), "stream.xbox.err_timeout"),
            (
                Error::Espera(Esperando::RespuestaSdp),
                "stream.xbox.err_no_answer",
            ),
            (
                Error::Espera(Esperando::CandidatosIce),
                "stream.xbox.err_no_answer",
            ),
            (
                Error::Espera(Esperando::ConexionWebRtc),
                "stream.xbox.err_lan",
            ),
            (Error::Espera(Esperando::Video), "stream.xbox.err_no_video"),
            (Error::Vencido, "settings.extras.xbox_err_expired"),
            (Error::SinCuenta, "settings.extras.xbox_err_expired"),
            (Error::Rechazado, "settings.extras.xbox_err_declined"),
            (
                Error::Xbox(2_148_916_233),
                "settings.extras.xbox_err_no_profile",
            ),
            (
                Error::Energia("RemoteManagementDisabled".into()),
                "stream.xbox.err_remote_off",
            ),
        ];
        for (e, clave) in casos {
            assert_eq!(texto_de_error(&e), chiaki_i18n::t(clave), "{e:?}");
        }
        assert!(texto_de_error(&Error::Energia("XboxNotPaired".into())).contains("XboxNotPaired"));
    }

    #[test]
    fn el_pedido_lleva_la_consola() {
        let p = pedido("F4000000000000A1", "Sala");
        assert_eq!(
            p.host_id,
            super::super::events::HostId::Xbox {
                id: "F4000000000000A1".into(),
                nombre: "Sala".into()
            }
        );
        assert_eq!(p.regist_key, [0; 16]);
        assert!(p.psn.is_none());
    }
}
