//! Extra: Xbox Remote Play en la ventana de stream (fase 2, en pruebas).
//!
//! `chiaki-xbox` abre la sesión con la consola y recibe su H.264 y su Opus por WebRTC. Acá se
//! los pasa a los mismos [`SessionCallbacks`] que usa la sesión de PlayStation, así el
//! decodificador, la ventana de GPU (Fluidez, VideoSR, HUD), el audio y las grabaciones
//! funcionan igual. El mando llega en la fase 3.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use chiaki_core::audio::AudioHeader;
use chiaki_core::session::{QuitReason, SessionCallbacks, SessionEvent, VideoFrame};
use chiaki_i18n::t;
use chiaki_settings::app_paths;
use chiaki_xbox::stream::{Etapa, Fin, Opciones, Receptor};
use chiaki_xbox::{cuenta, guardado, CuentaGuardada, Error, TokenStream};

use super::sessions::{ConnectRequest, MediaSettings, SessionShared};

/// La cuenta cifrada en `data/`.
pub fn ruta_cuenta() -> PathBuf {
    app_paths::base_path().join(guardado::ARCHIVO)
}

/// Refresca la cuenta guardada (y guarda el refresh token nuevo) y pide el token de Remote
/// Play. Devuelve también el refresh token recién refrescado, que pide `/connect`. Con
/// [`Error::Vencido`] borra la cuenta: hay que iniciar sesión otra vez.
pub fn cuenta_lista() -> Result<(TokenStream, String), Error> {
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
    let stream = cuenta::token_stream_de(&token)?;
    tracing::info!("xbox: Remote Play region {}", stream.region);
    Ok((stream, token.refresh_token))
}

/// El idioma de Axolot como lo espera la consola durante la sesión.
pub fn idioma_de_la_consola() -> &'static str {
    match chiaki_i18n::actual().id {
        "es-419" => "es-MX",
        "pt-BR" => "pt-BR",
        "de" => "de-DE",
        "fr" => "fr-FR",
        "ja" => "ja-JP",
        "zh-CN" => "zh-CN",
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
    let hilo = std::thread::Builder::new()
        .name("xbox-stream".into())
        .spawn(move || {
            let mut puente = Puente {
                callbacks: Arc::clone(&callbacks),
                shared,
                audio: false,
            };
            let resultado = cuenta_lista().and_then(|(token, refresh)| {
                chiaki_xbox::transmitir(&token, &refresh, &id, &opciones, &mut puente)
            });
            let salida = match resultado {
                Ok(r) => match r.fin {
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
                Err(Error::Cancelado) => None,
                Err(e) => {
                    tracing::warn!("xbox: stream failed: {e}");
                    Some((QuitReason::SessionRequestUnknown, texto_de_error(&e)))
                }
            };
            if let Some((reason, reason_str)) = salida {
                callbacks.event(SessionEvent::Quit { reason, reason_str });
            }
        })?;
    Ok(Box::new(move || {
        parar.store(true, Ordering::Relaxed);
        let _ = hilo.join();
    }))
}

/// Explicación para el aviso al cortarse el stream.
pub fn texto_de_error(e: &Error) -> String {
    match e {
        Error::Vencido | Error::SinCuenta => t!("settings.extras.xbox_err_expired").to_owned(),
        Error::Sesion(motivo) => t!("stream.xbox.err_session", motivo = motivo),
        Error::Espera(_) => t!("stream.xbox.err_timeout").to_owned(),
        Error::WebRtc(_) | Error::Red(_) => t!("stream.xbox.err_connection", error = e),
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
}

#[cfg(test)]
mod tests {
    use super::*;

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
