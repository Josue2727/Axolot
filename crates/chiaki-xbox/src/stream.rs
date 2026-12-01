//! Video y audio de la consola por WebRTC con str0m (sans-IO), como el reproductor de Greenlight
//! (`packages/player`, MIT): audio `sendrecv`, video `recvonly` (H.264) y los canales `chat`,
//! `control`, `input` y `message`.
//!
//! Al abrirse `message` se manda el saludo (`Handshake`); con el `HandshakeAck` van la
//! autorización por `control`, los metadatos del cliente por `input` y la configuración de la
//! pantalla por `message`. Después la consola manda el video. El mando va por `input` (ver
//! [`crate::mando`]) y la consola contesta por ahí con la vibración. El micrófono ([`Microfono`])
//! va en Opus por una pista de audio que se agrega con una renegociación, como Greenlight.
//!
//! Por ahora solo en la misma red: el candidato propio es la IP de la placa de red que sale a
//! internet (sin STUN/TURN).
//!
//! El log (en inglés) numera los pasos (`step 1/5` … `step 5/5`) con su tiempo y dice en cuál
//! se cortó y por qué. Nunca lleva tokens, el SDP ni direcciones IP: de los candidatos ICE solo
//! su clase (IPv4 privada, Teredo…) y si la consola está en la misma red que la PC.

use std::collections::VecDeque;
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::json;
use str0m::change::{SdpAnswer, SdpPendingOffer};
use str0m::channel::{ChannelConfig, ChannelData, ChannelId};
use str0m::format::{Codec, FormatParams};
use str0m::media::{Direction, Frequency, KeyframeRequestKind, MediaKind, MediaTime, Mid, Pt};
use str0m::net::{Protocol, Receive};
use str0m::stats::{MediaEgressStats, MediaIngressStats, PeerStats};
use str0m::{Candidate, Event, IceConnectionState, Input, Output, Rtc, RtcConfig};

use crate::cuenta::{self, TokenStream};
use crate::mando::{self, Mando, Reporte};
use crate::recuperar::{self, EsperaClave, Paso};
use crate::sesion::{self, CandidatoIce, Sesion};
use crate::{Error, Esperando, Result, id_nuevo};

/// La consola puede tardar en despertar del modo de espera.
const ESPERA_CONSOLA: Duration = Duration::from_secs(90);
const ESPERA_NEGOCIACION: Duration = Duration::from_secs(30);
const ESPERA_CONEXION: Duration = Duration::from_secs(20);
/// Con el WebRTC conectado, el primer cuadro de video tiene que llegar antes de esto.
const ESPERA_VIDEO: Duration = Duration::from_secs(20);
/// Cada cuánto va al log un resumen del stream.
const RESUMEN_CADA: Duration = Duration::from_secs(60);
/// Cada cuánto va al log cómo anduvieron la red y el video (como «Network (last 10 s)» de la
/// PS5); también es el intervalo de las estadísticas de str0m.
const RED_CADA: Duration = Duration::from_secs(10);
/// Un hueco entre cuadros más largo que esto ya se ve como un congelón.
const CONGELON: Duration = Duration::from_millis(250);
/// Sin paquetes de la consola durante este tiempo, el stream se da por cortado.
const SIN_DATOS: Duration = Duration::from_secs(10);
const MANTENER: Duration = Duration::from_secs(30);
/// Como mucho un pedido de cuadro clave cada medio segundo.
const ENTRE_PEDIDOS: Duration = Duration::from_millis(500);
/// Espera máxima por un paquete: el mando nuevo sale como mucho con este retraso.
const ESPERA_MAXIMA: Duration = Duration::from_millis(4);
/// Sin cambios, el estado del mando se repite cada tanto (Greenlight lo manda cada 16 ms).
const REPETIR_MANDO: Duration = Duration::from_millis(100);

/// Clave fija de `authorizationRequest` (Greenlight `channel/control.ts`).
const CLAVE_CONTROL: &str = "4BDB3609-C1F1-4195-9B37-FEFF45DA8B8E";
const ID_SALUDO: &str = "be0bfc6d-1e83-4c8a-90ed-fa8601c5a179";
const ID_INSTALACION: &str = "c97d7ee0-73b2-4239-bf1d-9d805a338429";

/// Lo que recibe la app. Se llama desde el hilo del stream: no tiene que bloquear.
pub trait Receptor {
    /// Un cuadro H.264 completo en Annex-B; `clave` si trae SPS o IDR.
    fn video(&mut self, annexb: &[u8], clave: bool);
    /// Un paquete Opus (48 kHz).
    fn audio(&mut self, opus: &[u8]);
    /// En qué paso va la conexión, para mostrarlo.
    fn etapa(&mut self, etapa: Etapa);
    /// Vibración del mando pedida por la consola (0 a 255 por motor; 0 y 0 la apaga).
    fn vibrar(&mut self, _izquierdo: u8, _derecho: u8) {}
    /// La consola recién despertaba y no llegó a prepararse: se pide otra sesión, una sola
    /// vez. Para avisarle a la persona que va a tardar un poco más.
    fn reintentando(&mut self) {}
}

/// Pasos de la conexión.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Etapa {
    /// Pidiendo la sesión al servidor de Xbox.
    Sesion,
    /// Esperando a que la consola esté lista (la despierta si estaba en espera).
    Consola,
    /// Intercambiando SDP e ICE.
    Negociando,
    /// Conectando por WebRTC.
    Conectando,
    /// Llegó el primer cuadro de video.
    Transmitiendo,
}

impl Etapa {
    /// Número del paso en el log (de 1 a 5).
    pub fn numero(self) -> u8 {
        match self {
            Etapa::Sesion => 1,
            Etapa::Consola => 2,
            Etapa::Negociando => 3,
            Etapa::Conectando => 4,
            Etapa::Transmitiendo => 5,
        }
    }

    /// Nombre del paso en el log.
    pub fn nombre(self) -> &'static str {
        match self {
            Etapa::Sesion => "session request",
            Etapa::Consola => "console ready",
            Etapa::Negociando => "SDP/ICE exchange",
            Etapa::Conectando => "WebRTC connection",
            Etapa::Transmitiendo => "first video frame",
        }
    }
}

/// Paquetes del micrófono que se guardan como mucho mientras el stream no los saca (100 ms con
/// los de 10 ms de la app); si hay más, se tiran los viejos.
const MIC_MAXIMO: usize = 10;
/// Un hueco más largo entre paquetes del micrófono (estuvo silenciado) adelanta el reloj RTP.
const MIC_PAUSA: Duration = Duration::from_millis(200);

/// El micrófono para la consola: la app deja acá los paquetes Opus de su captura (cualquier
/// configuración de Opus; el reloj RTP sale de cada paquete) y el stream los manda por WebRTC.
/// El primero dispara la renegociación que agrega la pista de audio.
#[derive(Debug, Default)]
pub struct Microfono {
    cola: Mutex<VecDeque<Vec<u8>>>,
}

impl Microfono {
    /// Un paquete Opus nuevo (de cualquier hilo).
    pub fn enviar(&self, opus: &[u8]) {
        let mut cola = self.cola.lock().unwrap_or_else(|e| e.into_inner());
        if cola.len() >= MIC_MAXIMO {
            cola.pop_front();
        }
        cola.push_back(opus.to_vec());
    }

    fn hay(&self) -> bool {
        !self
            .cola
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
    }

    fn sacar(&self) -> VecDeque<Vec<u8>> {
        std::mem::take(&mut *self.cola.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// Muestras a 48 kHz que dura un paquete Opus, por su byte TOC (RFC 6716, sección 3.1); `None`
/// si no es un paquete válido.
pub fn muestras_opus(paquete: &[u8]) -> Option<u64> {
    let toc = *paquete.first()?;
    let config = usize::from(toc >> 3);
    let por_cuadro: u64 = match config {
        // SILK: 10, 20, 40 y 60 ms.
        0..=11 => [480, 960, 1920, 2880][config % 4],
        // Híbrido: 10 y 20 ms.
        12..=15 => [480, 960][config % 2],
        // CELT: 2,5, 5, 10 y 20 ms.
        _ => [120, 240, 480, 960][config % 4],
    };
    let cuadros = match toc & 3 {
        0 => 1,
        1 | 2 => 2,
        _ => u64::from(*paquete.get(1)? & 0x3f),
    };
    (cuadros > 0).then_some(por_cuadro * cuadros)
}

/// Manda la oferta de la renegociación del micrófono y devuelve por dónde llega la respuesta
/// (o el error), sin trabar el bucle del stream.
type Renegociar<'a> = &'a dyn Fn(String) -> mpsc::Receiver<Result<String>>;

/// El micrófono en el bucle del stream.
enum Chat {
    /// Todavía no habló.
    Apagado,
    /// Esperando la respuesta de la consola a la oferta con la pista nueva.
    Negociando {
        mid: Mid,
        pendiente: SdpPendingOffer,
        respuesta: mpsc::Receiver<Result<String>>,
        desde: Instant,
    },
    /// Mandando el audio por `mid`.
    Activo {
        mid: Mid,
        pt: Pt,
        muestras: u64,
        ultimo: Option<Instant>,
    },
    /// No se pudo (queda en el log): los paquetes se tiran.
    Fallo,
}

/// Cómo arrancar y cómo controlar el stream desde otro hilo.
#[derive(Debug, Clone)]
pub struct Opciones {
    /// Idioma de la consola durante la sesión, como `es-MX` o `en-US`.
    pub idioma: String,
    /// Ponerlo en `true` corta el stream (y cierra la sesión).
    pub parar: Arc<AtomicBool>,
    /// Ponerlo en `true` pide un cuadro clave (por ejemplo, si el decodificador falló).
    pub cuadro_clave: Arc<AtomicBool>,
    /// Estado actual del mando; el stream lo manda a la consola cuando cambia.
    pub mando: Arc<Mutex<Mando>>,
    /// El micrófono de la app para la consola.
    pub microfono: Arc<Microfono>,
}

impl Opciones {
    pub fn nuevas(idioma: impl Into<String>) -> Self {
        Opciones {
            idioma: idioma.into(),
            parar: Arc::new(AtomicBool::new(false)),
            cuadro_clave: Arc::new(AtomicBool::new(false)),
            mando: Arc::new(Mutex::new(Mando::default())),
            microfono: Arc::new(Microfono::default()),
        }
    }
}

/// Por qué terminó un stream que llegó a conectar.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Fin {
    /// Se pidió parar ([`Opciones::parar`]).
    #[default]
    Pedido,
    /// La consola cerró la sesión (`serverInitiatedDisconnect`).
    Consola,
    /// Dejaron de llegar paquetes.
    SinDatos,
}

/// Lo que pasó en el stream.
#[derive(Debug, Clone, Default)]
pub struct Resumen {
    pub cuadros: u64,
    pub claves: u64,
    pub audio: u64,
    /// Paquetes del micrófono que salieron a la consola.
    pub microfono: u64,
    pub bytes: u64,
    /// Desde que se pidió la sesión hasta que conectó el WebRTC.
    pub conexion: Option<Duration>,
    /// Lo que duró conectado.
    pub duracion: Duration,
    pub fin: Fin,
    /// Huecos entre cuadros de más de 250 ms y el hueco más largo.
    pub congelones: u64,
    pub hueco_maximo: Duration,
    /// Pérdida de paquetes de la consola (promedio y máximo de cada intervalo, de 0 a 1).
    pub perdida_media: f32,
    pub perdida_maxima: f32,
    pub nacks: u64,
    pub plis: u64,
    /// Cuadros clave pedidos (al empezar o por un cuadro incompleto).
    pub pedidos_clave: u64,
    /// Extra: huecos de red tapados (se quedó la última imagen buena hasta el cuadro clave) y
    /// los cuadros que no se mostraron por eso.
    pub huecos_tapados: u64,
    pub cuadros_ocultos: u64,
    pub rtt_medio: Option<Duration>,
    pub rtt_maximo: Option<Duration>,
    /// Si la consola informó (RTCP) que recibe el micrófono: los paquetes que perdió.
    pub microfono_perdidos: Option<u64>,
}

/// Abre una sesión con la consola `consola` (su `serverId`), conecta el WebRTC y entrega el
/// video y el audio a `receptor` hasta que se pide parar, la consola corta o deja de mandar.
/// Bloquea: correrlo en un hilo propio. `refresh_token` tiene que estar recién refrescado.
pub fn transmitir(
    token: &TokenStream,
    refresh_token: &str,
    consola: &str,
    opciones: &Opciones,
    receptor: &mut dyn Receptor,
) -> Result<Resumen> {
    transmitir_con(
        token,
        &mut || cuenta::token_transferencia(refresh_token),
        consola,
        opciones,
        receptor,
    )
}

/// [`transmitir`] con el token de transferencia de otro lado (las pruebas no hablan con
/// Microsoft). Anota en el log cada paso y, si falla, en cuál y por qué.
fn transmitir_con(
    token: &TokenStream,
    token_transferencia: &mut dyn FnMut() -> Result<String>,
    consola: &str,
    opciones: &Opciones,
    receptor: &mut dyn Receptor,
) -> Result<Resumen> {
    let mut pasos = ConPasos::nuevo(receptor);
    let resultado = conectar(token, token_transferencia, consola, opciones, &mut pasos);
    if let Err(e) = &resultado {
        pasos.fallo(e);
    }
    resultado
}

fn conectar(
    token: &TokenStream,
    token_transferencia: &mut dyn FnMut() -> Result<String>,
    consola: &str,
    opciones: &Opciones,
    receptor: &mut ConPasos,
) -> Result<Resumen> {
    let inicio = receptor.inicio;
    let parar = || opciones.parar.load(Ordering::Relaxed);

    receptor.etapa(Etapa::Sesion);
    let mut abierta = Abierta::nueva(sesion::iniciar(token, consola, &opciones.idioma)?);

    receptor.etapa(Etapa::Consola);
    if let Err(e) = abierta
        .sesion
        .esperar_lista(ESPERA_CONSOLA, &mut *token_transferencia, &parar)
    {
        if !no_se_preparo(&e) {
            return Err(e);
        }
        // Justo después de despertarla, la consola a veces no llega a anotarse para el stream
        // y el servidor se rinde a los 90 s. La sesión siguiente sí anda (20 s en una Xbox One
        // S): se pide otra, una sola vez.
        tracing::warn!(
            "xbox: the console never got ready for the stream ({e}); it is probably still \
             waking up, asking for a new session once"
        );
        receptor.reintentando();
        drop(abierta);
        abierta = Abierta::nueva(sesion::iniciar(token, consola, &opciones.idioma)?);
        abierta
            .sesion
            .esperar_lista(ESPERA_CONSOLA, token_transferencia, &parar)?;
    }
    let sesion = abierta.sesion.clone();
    if parar() {
        return Err(Error::Cancelado);
    }

    receptor.etapa(Etapa::Negociando);
    let mut par = Par::nuevo()?;
    let t = Instant::now();
    let respuesta = sesion.negociar_sdp(&par.oferta, ESPERA_NEGOCIACION)?;
    tracing::info!(
        "xbox: SDP answer in {} ms: {}",
        t.elapsed().as_millis(),
        resumen_sdp(&respuesta)
    );
    par.aceptar(&respuesta)?;
    let propios = [CandidatoIce::propio(par.local.to_sdp_string())];
    let t = Instant::now();
    let remotos = sesion.negociar_ice(&propios, ESPERA_NEGOCIACION)?;
    tracing::info!(
        "xbox: console ICE in {} ms: {}",
        t.elapsed().as_millis(),
        resumen_candidatos(par.direccion.ip(), &remotos)
    );
    par.remotos(&remotos)?;
    abierta.mantener();

    // El micrófono renegocia por la API en otro hilo (sondea `/sdp` como la primera vez).
    let renegociar = |oferta: String| {
        let (listo, respuesta_chat) = mpsc::channel();
        let (sesion, anterior, propios) = (sesion.clone(), respuesta.clone(), propios.clone());
        let hilo = std::thread::Builder::new()
            .name("xbox-chat-sdp".into())
            .spawn(move || {
                let r = sesion.renegociar_chat(&oferta, &anterior, ESPERA_NEGOCIACION);
                let ok = r.is_ok();
                let _ = listo.send(r);
                // Con la oferta nueva la sesión vuelve atrás y el servidor espera otra vez el
                // ICE, como en la primera negociación: sin eso `/keepalive` contesta 400
                // («SessionInUnexpectedState: SdpExchangeComplete»). Los candidatos son los
                // mismos (la conexión no cambia).
                if ok {
                    let t = Instant::now();
                    match sesion.negociar_ice(&propios, ESPERA_NEGOCIACION) {
                        Ok(_) => tracing::info!(
                            "xbox: microphone: ICE sent again in {} ms",
                            t.elapsed().as_millis()
                        ),
                        Err(e) => tracing::warn!(
                            "xbox: microphone: the ICE exchange after the renegotiation failed: {e}"
                        ),
                    }
                }
            });
        if let Err(e) = hilo {
            tracing::warn!("xbox: could not start the microphone renegotiation: {e}");
        }
        respuesta_chat
    };
    receptor.etapa(Etapa::Conectando);
    par.bucle(inicio, opciones, receptor, &renegociar)
}

/// `Failed` porque la consola nunca se anotó en el servicio (`ProvisioningTimedOut …
/// ServerNeverRegistered … WaitingForServerToRegister`): todavía estaba despertando.
fn no_se_preparo(e: &Error) -> bool {
    matches!(e, Error::Sesion(m)
        if m.contains("ServerNeverRegistered") || m.contains("WaitingForServerToRegister"))
}

/// Pasa todo al receptor de la app y anota en el log cada paso con su número y su tiempo.
struct ConPasos<'a> {
    receptor: &'a mut dyn Receptor,
    inicio: Instant,
    actual: Option<(Etapa, Instant)>,
}

impl<'a> ConPasos<'a> {
    fn nuevo(receptor: &'a mut dyn Receptor) -> Self {
        ConPasos {
            receptor,
            inicio: Instant::now(),
            actual: None,
        }
    }

    /// En qué paso se cortó, después de cuánto y por qué.
    fn fallo(&self, e: &Error) {
        let total = self.inicio.elapsed().as_millis();
        match (e, self.actual) {
            (Error::Cancelado, Some((etapa, _))) => tracing::info!(
                "xbox: cancelled during step {}/5 ({}) after {total} ms",
                etapa.numero(),
                etapa.nombre()
            ),
            (_, Some((etapa, desde))) => tracing::warn!(
                "xbox: step {}/5 ({}) failed after {} ms (total {total} ms): {e}",
                etapa.numero(),
                etapa.nombre(),
                desde.elapsed().as_millis()
            ),
            (_, None) => tracing::warn!("xbox: stream failed after {total} ms: {e}"),
        }
    }
}

impl Receptor for ConPasos<'_> {
    fn video(&mut self, annexb: &[u8], clave: bool) {
        self.receptor.video(annexb, clave);
    }

    fn audio(&mut self, opus: &[u8]) {
        self.receptor.audio(opus);
    }

    fn vibrar(&mut self, izquierdo: u8, derecho: u8) {
        self.receptor.vibrar(izquierdo, derecho);
    }

    fn reintentando(&mut self) {
        self.receptor.reintentando();
    }

    fn etapa(&mut self, etapa: Etapa) {
        if let Some((anterior, desde)) = self.actual.take() {
            tracing::info!(
                "xbox: step {}/5 ({}) done in {} ms",
                anterior.numero(),
                anterior.nombre(),
                desde.elapsed().as_millis()
            );
        }
        if etapa == Etapa::Transmitiendo {
            tracing::info!(
                "xbox: step 5/5 ({}) {} ms after the start: streaming",
                etapa.nombre(),
                self.inicio.elapsed().as_millis()
            );
        } else {
            tracing::info!("xbox: step {}/5 ({})", etapa.numero(), etapa.nombre());
            self.actual = Some((etapa, Instant::now()));
        }
        self.receptor.etapa(etapa);
    }
}

/// La sesión abierta: la mantiene viva cada 30 s y la cierra al soltarse, pase lo que pase.
struct Abierta {
    sesion: Sesion,
    fin: Arc<AtomicBool>,
    hilo: Option<JoinHandle<()>>,
}

impl Abierta {
    fn nueva(sesion: Sesion) -> Self {
        Abierta {
            sesion,
            fin: Arc::new(AtomicBool::new(false)),
            hilo: None,
        }
    }

    fn mantener(&mut self) {
        let sesion = self.sesion.clone();
        let fin = self.fin.clone();
        self.hilo = std::thread::Builder::new()
            .name("xbox-keepalive".into())
            .spawn(move || {
                let mut ultimo = Instant::now();
                while !fin.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(250));
                    if ultimo.elapsed() >= MANTENER {
                        ultimo = Instant::now();
                        if let Err(e) = sesion.mantener() {
                            tracing::warn!("xbox: keepalive failed: {e}");
                        }
                    }
                }
            })
            .ok();
    }
}

impl Drop for Abierta {
    fn drop(&mut self) {
        self.fin.store(true, Ordering::Relaxed);
        if let Some(hilo) = self.hilo.take() {
            let _ = hilo.join();
        }
        match self.sesion.cerrar() {
            Ok(()) => tracing::info!("xbox: session closed on the server"),
            Err(e) => tracing::warn!("xbox: closing the session on the server failed: {e}"),
        }
    }
}

/// Los cuatro canales de datos que espera la consola.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Canal {
    Chat,
    Control,
    Input,
    Message,
}

impl Canal {
    const TODOS: [(Canal, &'static str, &'static str); 4] = [
        (Canal::Chat, "chat", "chatV1"),
        (Canal::Control, "control", "controlV1"),
        (Canal::Input, "input", "1.0"),
        (Canal::Message, "message", "messageV1"),
    ];

    fn de(nombre: &str) -> Option<Canal> {
        Canal::TODOS
            .iter()
            .find(|(_, n, _)| *n == nombre)
            .map(|(c, _, _)| *c)
    }
}

/// El extremo WebRTC: str0m más el socket UDP.
struct Par {
    rtc: Rtc,
    pendiente: Option<SdpPendingOffer>,
    oferta: String,
    socket: UdpSocket,
    direccion: SocketAddr,
    local: Candidate,
    audio: Mid,
    video: Mid,
    /// Paquetes UDP que salieron y que no se pudieron mandar (para el log).
    enviados: u64,
    fallos_envio: u64,
}

impl Par {
    fn nuevo() -> Result<Self> {
        let ip = ip_local()?;
        let socket = UdpSocket::bind(SocketAddr::new(ip, 0)).map_err(red)?;
        let direccion = socket.local_addr().map_err(red)?;
        let local = Candidate::host(direccion, "udp").map_err(|e| Error::WebRtc(e.to_string()))?;

        let mut config = RtcConfig::new()
            .clear_codecs()
            .set_stats_interval(Some(RED_CADA));
        let codecs = config.codec_config();
        codecs.add_config(
            111.into(),
            None,
            Codec::Opus,
            Frequency::FORTY_EIGHT_KHZ,
            Some(2),
            FormatParams {
                min_p_time: Some(10),
                use_inband_fec: Some(true),
                stereo: Some(true),
                ..Default::default()
            },
        );
        // Orden de Greenlight: Main (4d), Constrained Baseline (42e), Baseline (420).
        codecs.add_h264(102.into(), Some(103.into()), true, 0x4d_001f);
        codecs.add_h264(108.into(), Some(109.into()), true, 0x42_e01f);
        codecs.add_h264(127.into(), Some(121.into()), true, 0x42_001f);
        let mut rtc = config.build(Instant::now());
        rtc.add_local_candidate(local.clone());

        let mut cambio = rtc.sdp_api();
        let audio = cambio.add_media(MediaKind::Audio, Direction::SendRecv, None, None, None);
        let video = cambio.add_media(MediaKind::Video, Direction::RecvOnly, None, None, None);
        for (_, nombre, protocolo) in Canal::TODOS {
            cambio.add_channel_with_config(ChannelConfig {
                label: nombre.into(),
                ordered: true,
                protocol: protocolo.into(),
                ..Default::default()
            });
        }
        let (oferta, pendiente) = cambio
            .apply()
            .ok_or_else(|| Error::WebRtc("empty offer".into()))?;
        let mut par = Par {
            rtc,
            pendiente: Some(pendiente),
            oferta: oferta.to_sdp_string(),
            socket,
            direccion,
            local,
            audio,
            video,
            enviados: 0,
            fallos_envio: 0,
        };
        par.drenar(|_, _| {})?;
        tracing::info!(
            "xbox: local candidate: {}, UDP port {}",
            clase_ip(direccion.ip()),
            direccion.port()
        );
        Ok(par)
    }

    fn aceptar(&mut self, respuesta: &str) -> Result<()> {
        let respuesta = SdpAnswer::from_sdp_string(respuesta)
            .map_err(|e| Error::WebRtc(format!("bad SDP answer: {e}")))?;
        let pendiente = self
            .pendiente
            .take()
            .ok_or_else(|| Error::WebRtc("answer without offer".into()))?;
        self.rtc
            .sdp_api()
            .accept_answer(pendiente, respuesta)
            .map_err(|e| Error::WebRtc(format!("answer refused: {e}")))?;
        self.drenar(|_, _| {}).map(drop)
    }

    fn remotos(&mut self, candidatos: &[String]) -> Result<()> {
        let mut validos = 0;
        for texto in candidatos {
            match Candidate::from_sdp_string(texto) {
                Ok(c) => {
                    self.rtc.add_remote_candidate(c);
                    self.drenar(|_, _| {})?;
                    validos += 1;
                }
                // Sin el texto: lleva la dirección de la consola.
                Err(e) => tracing::info!("xbox: a console ICE candidate was ignored ({e})"),
            }
        }
        if validos == 0 {
            return Err(Error::WebRtc(
                "the console sent no usable ICE candidate".into(),
            ));
        }
        Ok(())
    }

    /// Saca todo lo que tiene str0m hasta el próximo plazo (la regla de str0m: después de cada
    /// cambio, vaciar `poll_output` hasta `Timeout`).
    fn drenar(&mut self, mut evento: impl FnMut(&mut Rtc, Event)) -> Result<Instant> {
        loop {
            match self
                .rtc
                .poll_output()
                .map_err(|e| Error::WebRtc(e.to_string()))?
            {
                Output::Timeout(t) => return Ok(t),
                Output::Transmit(t) => {
                    self.enviados += 1;
                    if let Err(e) = self.socket.send_to(&t.contents, t.destination) {
                        self.fallos_envio += 1;
                        // El primero va al log (sin la dirección); los demás solo se cuentan.
                        if self.fallos_envio == 1 {
                            tracing::warn!(
                                "xbox: sending to a {} candidate failed: {e}",
                                clase_ip(t.destination.ip())
                            );
                        }
                    }
                }
                Output::Event(e) => evento(&mut self.rtc, e),
            }
        }
    }

    /// Arranca la renegociación del micrófono como `addTrack` en el navegador: si la pista de
    /// audio ya manda (la consola aceptó `sendrecv`), una pista nueva; si no, la misma pasa a
    /// `sendrecv`.
    fn empezar_chat(&mut self, renegociar: Renegociar) -> Chat {
        let ya_manda = self
            .rtc
            .media(self.audio)
            .is_some_and(|m| m.direction().is_sending());
        let mut cambio = self.rtc.sdp_api();
        let mid = if ya_manda {
            cambio.add_media(MediaKind::Audio, Direction::SendRecv, None, None, None)
        } else {
            cambio.set_direction(self.audio, Direction::SendRecv);
            self.audio
        };
        let Some((oferta, pendiente)) = cambio.apply() else {
            tracing::warn!("xbox: microphone: nothing to renegotiate");
            return Chat::Fallo;
        };
        tracing::info!(
            "xbox: microphone: renegotiating ({})",
            if ya_manda {
                "new audio track"
            } else {
                "audio track now sends"
            }
        );
        Chat::Negociando {
            mid,
            pendiente,
            respuesta: renegociar(oferta.to_sdp_string()),
            desde: Instant::now(),
        }
    }

    /// Acepta la respuesta de la renegociación y busca con qué tipo de carga mandar el Opus.
    fn aceptar_chat(&mut self, mid: Mid, pendiente: SdpPendingOffer, sdp: &str) -> Result<Pt> {
        let respuesta = SdpAnswer::from_sdp_string(sdp)
            .map_err(|err| Error::WebRtc(format!("bad SDP answer: {err}")))?;
        self.rtc
            .sdp_api()
            .accept_answer(pendiente, respuesta)
            .map_err(|err| Error::WebRtc(format!("answer refused: {err}")))?;
        let manda = self
            .rtc
            .media(mid)
            .is_some_and(|m| m.direction().is_sending());
        self.rtc
            .writer(mid)
            .filter(|_| manda)
            .and_then(|w| {
                w.payload_params()
                    .find(|p| p.spec().codec == Codec::Opus)
                    .map(|p| p.pt())
            })
            .ok_or_else(|| Error::WebRtc("the console did not accept the audio track".into()))
    }

    /// Avanza el micrófono: arranca la renegociación con el primer paquete ya transmitiendo,
    /// acepta la respuesta y manda lo que haya. Devuelve si hay que vaciar str0m.
    fn microfono(
        &mut self,
        chat: &mut Chat,
        e: &mut Estado,
        opciones: &Opciones,
        renegociar: Renegociar,
    ) -> bool {
        let mic = &opciones.microfono;
        match chat {
            // Como Greenlight, que lo prende con el stream ya andando: con video y el saludo
            // hecho (no en medio de la apertura de los canales).
            Chat::Apagado if e.transmitiendo && e.saludado && mic.hay() => {
                *chat = self.empezar_chat(renegociar);
                mic.sacar();
                true
            }
            // Antes de transmitir solo sirve lo último (la cola ya tira lo viejo).
            Chat::Apagado => false,
            Chat::Fallo => {
                mic.sacar();
                false
            }
            Chat::Negociando {
                respuesta, desde, ..
            } => {
                mic.sacar();
                let resultado = match respuesta.try_recv() {
                    Err(mpsc::TryRecvError::Empty) => return false,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        Err(Error::WebRtc("no renegotiation thread".into()))
                    }
                    Ok(r) => r,
                };
                let ms = desde.elapsed().as_millis();
                let Chat::Negociando { mid, pendiente, .. } = std::mem::replace(chat, Chat::Fallo)
                else {
                    return false;
                };
                let pt = resultado.and_then(|sdp| {
                    tracing::info!(
                        "xbox: microphone SDP answer in {ms} ms: {}",
                        resumen_sdp(&sdp)
                    );
                    self.aceptar_chat(mid, pendiente, &sdp)
                });
                match pt {
                    Ok(pt) => {
                        tracing::info!("xbox: microphone on");
                        *chat = Chat::Activo {
                            mid,
                            pt,
                            muestras: 0,
                            ultimo: None,
                        };
                    }
                    Err(err) => tracing::warn!("xbox: microphone unavailable: {err}"),
                }
                true
            }
            Chat::Activo {
                mid,
                pt,
                muestras,
                ultimo,
            } => {
                let paquetes = mic.sacar();
                for paquete in &paquetes {
                    let Some(duracion) = muestras_opus(paquete) else {
                        continue;
                    };
                    let ahora = Instant::now();
                    if let Some(pausa) = ultimo.map(|u| ahora.duration_since(u))
                        && pausa > MIC_PAUSA
                    {
                        *muestras += pausa.as_millis() as u64 * 48;
                    }
                    *ultimo = Some(ahora);
                    let tiempo = MediaTime::new(*muestras, Frequency::FORTY_EIGHT_KHZ);
                    *muestras += duracion;
                    let Some(w) = self.rtc.writer(*mid) else {
                        break;
                    };
                    match w.write(*pt, ahora, tiempo, paquete.as_slice()) {
                        Ok(()) => e.resumen.microfono += 1,
                        Err(err) => {
                            if e.fallos_mic == 0 {
                                tracing::warn!("xbox: microphone packet not sent: {err}");
                            }
                            e.fallos_mic += 1;
                        }
                    }
                }
                !paquetes.is_empty()
            }
        }
    }

    fn bucle(
        mut self,
        inicio: Instant,
        opciones: &Opciones,
        receptor: &mut dyn Receptor,
        renegociar: Renegociar,
    ) -> Result<Resumen> {
        let mut e = Estado::nuevo(self.audio, self.video);
        let mut chat = Chat::Apagado;
        let espera_desde = Instant::now();
        let mut buf = vec![0u8; 2000];
        let mut plazo = self.drenar(|rtc, ev| e.evento(rtc, ev, receptor))?;
        let mut proximo_resumen = Instant::now() + RESUMEN_CADA;
        let mut proximo_red = Instant::now() + RED_CADA;
        loop {
            if opciones.parar.load(Ordering::Relaxed) {
                e.fin.get_or_insert(Fin::Pedido);
            }
            if let Some(fin) = e.fin {
                e.resumen.fin = fin;
                break;
            }
            match e.conectado {
                None if espera_desde.elapsed() > ESPERA_CONEXION => {
                    tracing::warn!(
                        "xbox: no WebRTC connection after {} s: ICE {:?}, {} UDP packets \
                         received from the console, {} sent ({} failed)",
                        ESPERA_CONEXION.as_secs(),
                        e.ice,
                        e.recibidos,
                        self.enviados,
                        self.fallos_envio
                    );
                    return Err(Error::Espera(Esperando::ConexionWebRtc));
                }
                Some(desde) if !e.transmitiendo && desde.elapsed() > ESPERA_VIDEO => {
                    tracing::warn!(
                        "xbox: connected but no video after {} s: channels {}, handshake {}, \
                         {} video packets",
                        ESPERA_VIDEO.as_secs(),
                        e.canales_abiertos(),
                        if e.saludado { "done" } else { "not answered" },
                        e.resumen.cuadros
                    );
                    return Err(Error::Espera(Esperando::Video));
                }
                Some(_) if e.ultimo_dato.elapsed() > SIN_DATOS => {
                    tracing::warn!(
                        "xbox: nothing from the console for {} s (ICE {:?})",
                        SIN_DATOS.as_secs(),
                        e.ice
                    );
                    e.fin = Some(Fin::SinDatos);
                    continue;
                }
                _ => {}
            }
            if Instant::now() >= proximo_resumen {
                proximo_resumen += RESUMEN_CADA;
                tracing::info!(
                    "xbox: streaming: {} frames ({} key), {} audio packets, {} microphone \
                     packets, {} MB so far",
                    e.resumen.cuadros,
                    e.resumen.claves,
                    e.resumen.audio,
                    e.resumen.microfono,
                    e.resumen.bytes / 1_000_000
                );
            }
            if Instant::now() >= proximo_red {
                proximo_red += RED_CADA;
                if e.transmitiendo {
                    e.red.informar(e.resumen.microfono > 0);
                }
            }
            if opciones.cuadro_clave.swap(false, Ordering::Relaxed) {
                e.pedir_clave(&mut self.rtc);
                plazo = self.drenar(|rtc, ev| e.evento(rtc, ev, receptor))?;
            }
            let mando = *opciones.mando.lock().unwrap_or_else(|e| e.into_inner());
            if e.enviar_mando(&mut self.rtc, &mando) {
                plazo = self.drenar(|rtc, ev| e.evento(rtc, ev, receptor))?;
            }
            if self.microfono(&mut chat, &mut e, opciones, renegociar) {
                plazo = self.drenar(|rtc, ev| e.evento(rtc, ev, receptor))?;
            }
            e.vibracion(receptor);

            let espera = plazo
                .saturating_duration_since(Instant::now())
                .clamp(Duration::from_millis(1), ESPERA_MAXIMA);
            self.socket.set_read_timeout(Some(espera)).map_err(red)?;
            let leido = match self.socket.recv_from(&mut buf) {
                Ok(l) => Some(l),
                // Windows avisa con ConnectionReset cuando un candidato no responde (ICMP).
                Err(err)
                    if matches!(
                        err.kind(),
                        std::io::ErrorKind::WouldBlock
                            | std::io::ErrorKind::TimedOut
                            | std::io::ErrorKind::ConnectionReset
                    ) =>
                {
                    None
                }
                Err(err) => return Err(red(err)),
            };
            let ahora = Instant::now();
            let entrada = match leido {
                Some((n, origen)) => {
                    let Ok(contenido) = buf[..n].try_into() else {
                        continue;
                    };
                    if e.recibidos == 0 {
                        tracing::info!(
                            "xbox: first UDP packet from the console ({}) after {} ms",
                            clase_ip(origen.ip()),
                            espera_desde.elapsed().as_millis()
                        );
                    }
                    e.recibidos += 1;
                    e.ultimo_dato = ahora;
                    Input::Receive(
                        ahora,
                        Receive {
                            proto: Protocol::Udp,
                            source: origen,
                            destination: self.direccion,
                            contents: contenido,
                        },
                    )
                }
                None => Input::Timeout(ahora),
            };
            self.rtc
                .handle_input(entrada)
                .map_err(|err| Error::WebRtc(err.to_string()))?;
            plazo = self.drenar(|rtc, ev| e.evento(rtc, ev, receptor))?;
            if e.conectado.is_some() && e.resumen.conexion.is_none() {
                e.resumen.conexion = Some(inicio.elapsed());
            }
        }
        if let Some(desde) = e.conectado {
            e.resumen.duracion = desde.elapsed();
        }
        if e.transmitiendo {
            e.red.terminar(&mut e.resumen);
        }
        if e.vibrando_hasta.is_some() {
            receptor.vibrar(0, 0);
        }
        self.rtc.disconnect();
        tracing::info!(
            "xbox: stream ended ({:?}) after {} s: {} frames ({} key), {} audio packets, {} \
             microphone packets, {} MB",
            e.resumen.fin,
            e.resumen.duracion.as_secs(),
            e.resumen.cuadros,
            e.resumen.claves,
            e.resumen.audio,
            e.resumen.microfono,
            e.resumen.bytes / 1_000_000
        );
        Ok(e.resumen)
    }
}

/// Lo que va pasando en el bucle.
struct Estado {
    audio: Mid,
    video: Mid,
    canales: Vec<(ChannelId, Canal)>,
    conectado: Option<Instant>,
    ultimo_dato: Instant,
    /// Para el log si no conecta: último estado ICE y paquetes UDP recibidos.
    ice: IceConnectionState,
    recibidos: u64,
    /// Paquetes del micrófono que str0m no aceptó (solo el primero va al log).
    fallos_mic: u64,
    /// El saludo terminó: `control` e `input` reciben lo suyo apenas se abren.
    saludado: bool,
    control_listo: bool,
    input_listo: bool,
    /// Secuencia de los paquetes de `input` (el 0 fue el de metadatos).
    secuencia: u32,
    /// Se avisó a la consola de que hay un mando (`gamepadChanged`).
    mando_conectado: bool,
    /// Último estado del mando enviado y cuándo.
    ultimo_mando: Option<(Mando, Instant)>,
    /// Vibración pedida con espera: cuándo empieza, motores y cuándo termina.
    vibracion_pendiente: Option<(Instant, u8, u8, Instant)>,
    vibrando_hasta: Option<Instant>,
    ultimo_pedido: Option<Instant>,
    transmitiendo: bool,
    /// Ya llegó un cuadro clave (SPS o IDR). Antes no se decodifica nada (sin SPS el
    /// decodificador solo da errores) y se pide uno cada [`ENTRE_PEDIDOS`]: la consola no
    /// siempre empieza con uno y, sin pedirlo, el próximo llegaba a los 20–40 s (pantalla negra).
    clave_vista: bool,
    /// Cuadros descartados antes del primer cuadro clave (para el log).
    antes_de_la_clave: u32,
    /// Extra: tras un hueco de red, los cuadros hasta el próximo cuadro clave no se muestran.
    espera_clave: EsperaClave,
    inicio: Instant,
    fin: Option<Fin>,
    resumen: Resumen,
    red: Red,
}

impl Estado {
    fn nuevo(audio: Mid, video: Mid) -> Self {
        let ahora = Instant::now();
        Estado {
            audio,
            video,
            canales: Vec::new(),
            conectado: None,
            ultimo_dato: ahora,
            ice: IceConnectionState::New,
            recibidos: 0,
            fallos_mic: 0,
            saludado: false,
            control_listo: false,
            input_listo: false,
            secuencia: 1,
            mando_conectado: false,
            ultimo_mando: None,
            vibracion_pendiente: None,
            vibrando_hasta: None,
            ultimo_pedido: None,
            transmitiendo: false,
            clave_vista: false,
            antes_de_la_clave: 0,
            espera_clave: EsperaClave::default(),
            inicio: ahora,
            fin: None,
            resumen: Resumen::default(),
            red: Red::nueva(ahora),
        }
    }

    fn evento(&mut self, rtc: &mut Rtc, ev: Event, receptor: &mut dyn Receptor) {
        match ev {
            Event::Connected => {
                tracing::info!(
                    "xbox: WebRTC connected (ICE and DTLS) after {} ms",
                    self.inicio.elapsed().as_millis()
                );
                self.conectado = Some(Instant::now());
            }
            Event::IceConnectionStateChange(estado) => {
                tracing::info!(
                    "xbox: ICE {estado:?} after {} ms",
                    self.inicio.elapsed().as_millis()
                );
                if estado == IceConnectionState::Disconnected {
                    tracing::warn!("xbox: ICE disconnected; waiting for packets");
                }
                self.ice = estado;
            }
            Event::ChannelOpen(id, nombre) => {
                let Some(canal) = Canal::de(&nombre) else {
                    tracing::debug!("xbox: unknown channel {nombre}");
                    return;
                };
                tracing::info!("xbox: channel {nombre} open");
                self.canales.push((id, canal));
                match canal {
                    Canal::Message => {
                        let saludo = json!({
                            "type": "Handshake",
                            "version": "messageV1",
                            "id": ID_SALUDO,
                            "cv": "0",
                        });
                        self.enviar(rtc, Canal::Message, saludo.to_string().as_bytes());
                    }
                    Canal::Control | Canal::Input if self.saludado => self.completar_saludo(rtc),
                    _ => {}
                }
            }
            Event::ChannelData(d) => self.dato(rtc, d, receptor),
            Event::ChannelClose(id) => {
                if let Some((_, canal)) = self.canales.iter().find(|(i, _)| *i == id) {
                    tracing::info!("xbox: channel {canal:?} closed");
                }
            }
            Event::MediaData(d) if d.mid == self.video => {
                let clave = es_clave(&d.data);
                self.resumen.cuadros += 1;
                self.resumen.bytes += d.data.len() as u64;
                if clave {
                    self.resumen.claves += 1;
                }
                self.red.cuadro(d.data.len(), clave);
                if !d.contiguous {
                    self.pedir_clave(rtc);
                }
                if !self.transmitiendo {
                    self.transmitiendo = true;
                    tracing::info!(
                        "xbox: first video frame ({} bytes, key: {clave})",
                        d.data.len()
                    );
                    receptor.etapa(Etapa::Transmitiendo);
                }
                if !self.clave_vista {
                    if !clave {
                        self.antes_de_la_clave += 1;
                        self.pedir_clave(rtc);
                        return;
                    }
                    self.clave_vista = true;
                    tracing::info!(
                        "xbox: first key frame after {} ms ({} frames skipped before it)",
                        self.inicio.elapsed().as_millis(),
                        self.antes_de_la_clave
                    );
                }
                // Extra: se perdieron paquetes antes de este cuadro (y no es clave): él y los que
                // siguen se decodificarían sobre un cuadro que no llegó (manchas, bloques). Queda
                // la última imagen buena hasta el próximo cuadro clave, que se pide.
                match self
                    .espera_clave
                    .cuadro(!d.contiguous && !clave, clave, Instant::now())
                {
                    Paso::Mostrar => {}
                    Paso::Descartar => {
                        self.resumen.cuadros_ocultos += 1;
                        self.pedir_clave(rtc);
                        return;
                    }
                    Paso::Recuperado {
                        espera,
                        descartados,
                    } => {
                        self.resumen.huecos_tapados += 1;
                        tracing::info!(
                            "xbox: clean key frame {} ms after a gap ({descartados} frames hidden)",
                            espera.as_millis()
                        );
                    }
                    Paso::SinClave { descartados } => {
                        self.resumen.huecos_tapados += 1;
                        tracing::warn!(
                            "xbox: no key frame within {} ms of a gap ({descartados} frames \
                             hidden); showing frames again",
                            recuperar::ESPERA_MAXIMA.as_millis()
                        );
                    }
                }
                receptor.video(&d.data, clave);
            }
            Event::MediaData(d) if d.mid == self.audio => {
                self.resumen.audio += 1;
                receptor.audio(&d.data);
            }
            Event::MediaAdded(m) => tracing::debug!("xbox: media {:?} {:?}", m.kind, m.direction),
            Event::MediaIngressStats(s) if s.mid == self.video => self.red.video(&s),
            // Lo único que sale es el micrófono.
            Event::MediaEgressStats(s) => self.red.microfono(&s),
            Event::PeerStats(s) => self.red.par(&s),
            _ => {}
        }
    }

    /// Los canales abiertos, para el log (`chat, control, input, message` o `none`).
    fn canales_abiertos(&self) -> String {
        let nombres: Vec<&str> = Canal::TODOS
            .iter()
            .filter(|(c, _, _)| self.canales.iter().any(|(_, abierto)| abierto == c))
            .map(|(_, nombre, _)| *nombre)
            .collect();
        if nombres.is_empty() {
            "none".into()
        } else {
            nombres.join(", ")
        }
    }

    fn id(&self, canal: Canal) -> Option<ChannelId> {
        self.canales
            .iter()
            .find(|(_, c)| *c == canal)
            .map(|(id, _)| *id)
    }

    /// Todo se manda como binario, igual que el navegador (`TextEncoder`).
    fn enviar(&self, rtc: &mut Rtc, canal: Canal, datos: &[u8]) -> bool {
        let Some(mut ch) = self.id(canal).and_then(|id| rtc.channel(id)) else {
            return false;
        };
        match ch.write(true, datos) {
            Ok(_) => true,
            Err(e) => {
                tracing::warn!("xbox: write on {canal:?} failed: {e}");
                false
            }
        }
    }

    fn dato(&mut self, rtc: &mut Rtc, d: ChannelData, receptor: &mut dyn Receptor) {
        let Some(canal) = self
            .canales
            .iter()
            .find(|(i, _)| *i == d.id)
            .map(|(_, c)| *c)
        else {
            return;
        };
        if canal == Canal::Input {
            match mando::leer_reporte(&d.data) {
                Some(Reporte::Vibracion(v)) if v.indice == 0 => {
                    tracing::trace!("xbox: vibration {v:?}");
                    let (izq, der) = (mando::intensidad(v.izquierdo), mando::intensidad(v.derecho));
                    let desde = Instant::now() + Duration::from_millis(v.espera_ms.into());
                    let hasta = desde + Duration::from_millis(v.duracion_ms.into());
                    if izq == 0 && der == 0 {
                        self.vibracion_pendiente = None;
                        if self.vibrando_hasta.take().is_some() {
                            receptor.vibrar(0, 0);
                        }
                    } else {
                        self.vibracion_pendiente = Some((desde, izq, der, hasta));
                        self.vibracion(receptor);
                    }
                }
                Some(Reporte::Pantalla { ancho, alto }) => {
                    tracing::info!("xbox: console video {ancho}x{alto}");
                }
                _ => tracing::trace!("xbox: {} bytes on input", d.data.len()),
            }
            return;
        }
        if canal != Canal::Message {
            tracing::trace!("xbox: {} bytes on {canal:?}", d.data.len());
            return;
        }
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&d.data) else {
            tracing::debug!("xbox: message that is not JSON ({} bytes)", d.data.len());
            return;
        };
        match v["type"].as_str().unwrap_or_default() {
            "HandshakeAck" => {
                tracing::info!("xbox: handshake done");
                self.saludado = true;
                self.completar_saludo(rtc);
                self.configurar(rtc);
            }
            "TransactionStart" | "Message" => {
                let destino = v["target"].as_str().unwrap_or_default();
                let id = v["id"].as_str().unwrap_or_default();
                tracing::info!("xbox: console message {destino}");
                match destino {
                    "/streaming/sessionLifetimeManagement/serverInitiatedDisconnect" => {
                        self.transaccion(rtc, id, json!(""));
                        self.fin = Some(Fin::Consola);
                    }
                    "/streaming/systemUi/messages/ShowMessageDialog" => {
                        // Como aceptar el diálogo (Greenlight pregunta; acá todavía no hay UI).
                        self.transaccion(rtc, id, json!({ "Result": 0 }));
                    }
                    _ => {}
                }
            }
            otro => tracing::debug!("xbox: message type {otro}"),
        }
    }

    /// `control`: autorización y mando 0; `input`: metadatos del cliente. Cada uno una vez.
    fn completar_saludo(&mut self, rtc: &mut Rtc) {
        if !self.control_listo {
            let autorizacion =
                json!({ "message": "authorizationRequest", "accessKey": CLAVE_CONTROL });
            if self.enviar(rtc, Canal::Control, autorizacion.to_string().as_bytes()) {
                self.control_listo = true;
                for agregado in [true, false] {
                    let mando = json!({ "message": "gamepadChanged", "gamepadIndex": 0, "wasAdded": agregado });
                    self.enviar(rtc, Canal::Control, mando.to_string().as_bytes());
                }
            }
        }
        if !self.input_listo {
            let ms = self.inicio.elapsed().as_secs_f64() * 1000.0;
            self.input_listo = self.enviar(rtc, Canal::Input, &metadatos_cliente(0, ms));
        }
    }

    /// Lo que manda `sendConfig` de Greenlight: interfaz del sistema, pantalla 1080p, sin táctil.
    fn configurar(&mut self, rtc: &mut Rtc) {
        let mensajes = [
            (
                "/streaming/systemUi/configuration",
                json!({ "version": [0, 2, 0], "systemUis": [] }),
            ),
            (
                "/streaming/properties/clientappinstallidchanged",
                json!({ "clientAppInstallId": ID_INSTALACION }),
            ),
            (
                "/streaming/characteristics/orientationchanged",
                json!({ "orientation": 0 }),
            ),
            (
                "/streaming/characteristics/touchinputenabledchanged",
                json!({ "touchInputEnabled": false }),
            ),
            (
                "/streaming/characteristics/clientdevicecapabilities",
                json!({}),
            ),
            (
                "/streaming/characteristics/dimensionschanged",
                json!({
                    "horizontal": 1920,
                    "vertical": 1080,
                    "preferredWidth": 1920,
                    "preferredHeight": 1080,
                    "safeAreaLeft": 0,
                    "safeAreaTop": 0,
                    "safeAreaRight": 1920,
                    "safeAreaBottom": 1080,
                    "supportsCustomResolution": true,
                }),
            ),
        ];
        for (destino, contenido) in mensajes {
            let m = json!({
                "type": "Message",
                "content": contenido.to_string(),
                "id": id_nuevo(),
                "target": destino,
                "cv": "",
            });
            self.enviar(rtc, Canal::Message, m.to_string().as_bytes());
        }
    }

    fn transaccion(&mut self, rtc: &mut Rtc, id: &str, contenido: serde_json::Value) {
        let m = json!({
            "type": "TransactionComplete",
            "content": contenido.to_string(),
            "id": id,
            "cv": "",
        });
        self.enviar(rtc, Canal::Message, m.to_string().as_bytes());
    }

    /// Manda el mando si cambió o si pasó [`REPETIR_MANDO`] (la primera vez avisa con
    /// `gamepadChanged` que hay uno). Devuelve si escribió algo.
    fn enviar_mando(&mut self, rtc: &mut Rtc, m: &Mando) -> bool {
        let igual = self
            .ultimo_mando
            .is_some_and(|(u, t)| u == *m && t.elapsed() < REPETIR_MANDO);
        if !(self.saludado && self.control_listo && self.input_listo) || igual {
            return false;
        }
        if !self.mando_conectado {
            let aviso = json!({ "message": "gamepadChanged", "gamepadIndex": 0, "wasAdded": true });
            if !self.enviar(rtc, Canal::Control, aviso.to_string().as_bytes()) {
                return false;
            }
            self.mando_conectado = true;
            tracing::info!("xbox: controller connected");
        }
        let ms = self.inicio.elapsed().as_secs_f64() * 1000.0;
        if self.enviar(rtc, Canal::Input, &mando::paquete(self.secuencia, ms, 0, m)) {
            self.secuencia = self.secuencia.wrapping_add(1);
            self.ultimo_mando = Some((*m, Instant::now()));
        }
        true
    }

    /// Arranca la vibración que esperaba y apaga la que terminó.
    fn vibracion(&mut self, receptor: &mut dyn Receptor) {
        let ahora = Instant::now();
        if let Some((desde, izq, der, hasta)) = self.vibracion_pendiente
            && ahora >= desde
        {
            self.vibracion_pendiente = None;
            receptor.vibrar(izq, der);
            self.vibrando_hasta = Some(hasta);
        }
        if let Some(hasta) = self.vibrando_hasta
            && ahora >= hasta
        {
            self.vibrando_hasta = None;
            receptor.vibrar(0, 0);
        }
    }

    /// PLI por RTCP si se negoció, y además `videoKeyframeRequested` por `control`.
    fn pedir_clave(&mut self, rtc: &mut Rtc) {
        if self
            .ultimo_pedido
            .is_some_and(|t| t.elapsed() < ENTRE_PEDIDOS)
        {
            return;
        }
        self.ultimo_pedido = Some(Instant::now());
        self.red.pedidos_clave += 1;
        if let Some(mut w) = rtc.writer(self.video)
            && w.is_request_keyframe_possible(KeyframeRequestKind::Pli)
        {
            let _ = w.request_keyframe(None, KeyframeRequestKind::Pli);
        }
        let pedido = json!({ "message": "videoKeyframeRequested", "ifrRequested": true });
        self.enviar(rtc, Canal::Control, pedido.to_string().as_bytes());
    }
}

/// Cómo anduvieron la red y el video. Cada [`RED_CADA`] va al log lo de esos segundos (desde
/// el primer cuadro) y al final el total de la sesión, que también queda en [`Resumen`]. Lo
/// de str0m (pérdida, NACK, PLI, RTT, lo que la consola dice del micrófono) llega con sus
/// estadísticas, también cada [`RED_CADA`].
struct Red {
    /// Lo de la ventana actual.
    desde: Instant,
    cuadros: u64,
    bytes: u64,
    claves: u64,
    congelones: u64,
    hueco_maximo: Duration,
    perdida_suma: f32,
    perdida_cuenta: u32,
    perdida_maxima: f32,
    /// Acumulados de str0m (paquetes, NACK y PLI de video) al empezar la ventana y ahora.
    video_antes: (u64, u64, u64),
    video_ahora: (u64, u64, u64),
    pedidos_antes: u64,
    pedidos_clave: u64,
    rtt: Option<Duration>,
    /// Lo de toda la sesión.
    ultimo_cuadro: Option<Instant>,
    total_congelones: u64,
    total_hueco_maximo: Duration,
    total_perdida_suma: f32,
    total_perdida_cuenta: u32,
    total_perdida_maxima: f32,
    rtt_suma: Duration,
    rtt_cuenta: u32,
    rtt_maximo: Option<Duration>,
    /// Micrófono: paquetes enviados y, si la consola ya informó, los que perdió.
    mic_enviados: u64,
    mic_perdidos: Option<u64>,
}

impl Red {
    fn nueva(ahora: Instant) -> Self {
        Red {
            desde: ahora,
            cuadros: 0,
            bytes: 0,
            claves: 0,
            congelones: 0,
            hueco_maximo: Duration::ZERO,
            perdida_suma: 0.0,
            perdida_cuenta: 0,
            perdida_maxima: 0.0,
            video_antes: (0, 0, 0),
            video_ahora: (0, 0, 0),
            pedidos_antes: 0,
            pedidos_clave: 0,
            rtt: None,
            ultimo_cuadro: None,
            total_congelones: 0,
            total_hueco_maximo: Duration::ZERO,
            total_perdida_suma: 0.0,
            total_perdida_cuenta: 0,
            total_perdida_maxima: 0.0,
            rtt_suma: Duration::ZERO,
            rtt_cuenta: 0,
            rtt_maximo: None,
            mic_enviados: 0,
            mic_perdidos: None,
        }
    }

    fn cuadro(&mut self, bytes: usize, clave: bool) {
        let ahora = Instant::now();
        match self.ultimo_cuadro {
            Some(antes) => {
                let hueco = ahora - antes;
                self.hueco_maximo = self.hueco_maximo.max(hueco);
                self.total_hueco_maximo = self.total_hueco_maximo.max(hueco);
                if hueco > CONGELON {
                    self.congelones += 1;
                    self.total_congelones += 1;
                }
            }
            // La primera ventana empieza con el primer cuadro.
            None => self.desde = ahora,
        }
        self.ultimo_cuadro = Some(ahora);
        self.cuadros += 1;
        self.bytes += bytes as u64;
        if clave {
            self.claves += 1;
        }
    }

    fn video(&mut self, s: &MediaIngressStats) {
        self.video_ahora = (s.packets, s.nacks, s.plis);
    }

    fn microfono(&mut self, s: &MediaEgressStats) {
        if s.packets > 0 {
            self.mic_enviados = s.packets;
            if let Some(r) = &s.remote {
                self.mic_perdidos = Some(r.packets_lost);
            }
        }
    }

    fn par(&mut self, s: &PeerStats) {
        if let Some(rtt) = s.rtt {
            self.rtt = Some(rtt);
            self.rtt_suma += rtt;
            self.rtt_cuenta += 1;
            self.rtt_maximo = Some(self.rtt_maximo.map_or(rtt, |m| m.max(rtt)));
        }
        if let Some(p) = s.ingress_loss_fraction.filter(|p| p.is_finite()) {
            let p = p.clamp(0.0, 1.0);
            self.perdida_suma += p;
            self.perdida_cuenta += 1;
            self.perdida_maxima = self.perdida_maxima.max(p);
            self.total_perdida_suma += p;
            self.total_perdida_cuenta += 1;
            self.total_perdida_maxima = self.total_perdida_maxima.max(p);
        }
    }

    /// Lo del micrófono para el log, si salió algo.
    fn texto_microfono(&self) -> String {
        match self.mic_perdidos {
            Some(perdidos) => format!(
                "; microphone {} packets sent, the console got them ({perdidos} lost)",
                self.mic_enviados
            ),
            None => format!(
                "; microphone {} packets sent, no report from the console yet",
                self.mic_enviados
            ),
        }
    }

    /// Al log lo de la ventana y empieza otra.
    fn informar(&mut self, microfono: bool) {
        let segundos = self.desde.elapsed().as_secs_f64().max(0.001);
        let (paquetes, nacks, plis) = (
            self.video_ahora.0.saturating_sub(self.video_antes.0),
            self.video_ahora.1.saturating_sub(self.video_antes.1),
            self.video_ahora.2.saturating_sub(self.video_antes.2),
        );
        tracing::info!(
            "xbox: network (last {:.0} s): {} frames ({:.1} fps, {} key), {:.2} Mbit/s, longest \
             gap {} ms, {} freezes; {paquetes} video packets, loss {:.2}% (max {:.2}%), \
             {nacks} NACKs, {plis} PLIs, {} key frame requests; RTT {}{}",
            segundos,
            self.cuadros,
            self.cuadros as f64 / segundos,
            self.claves,
            self.bytes as f64 * 8.0 / segundos / 1e6,
            self.hueco_maximo.as_millis(),
            self.congelones,
            100.0 * self.perdida_suma / self.perdida_cuenta.max(1) as f32,
            100.0 * self.perdida_maxima,
            self.pedidos_clave - self.pedidos_antes,
            self.rtt
                .map_or_else(|| "unknown".to_owned(), |r| format!("{} ms", r.as_millis())),
            if microfono {
                self.texto_microfono()
            } else {
                String::new()
            }
        );
        self.desde = Instant::now();
        self.cuadros = 0;
        self.bytes = 0;
        self.claves = 0;
        self.congelones = 0;
        self.hueco_maximo = Duration::ZERO;
        self.perdida_suma = 0.0;
        self.perdida_cuenta = 0;
        self.perdida_maxima = 0.0;
        self.video_antes = self.video_ahora;
        self.pedidos_antes = self.pedidos_clave;
    }

    /// El total de la sesión, al log y a `resumen`.
    fn terminar(&self, resumen: &mut Resumen) {
        resumen.congelones = self.total_congelones;
        resumen.hueco_maximo = self.total_hueco_maximo;
        resumen.perdida_media = self.total_perdida_suma / self.total_perdida_cuenta.max(1) as f32;
        resumen.perdida_maxima = self.total_perdida_maxima;
        resumen.nacks = self.video_ahora.1;
        resumen.plis = self.video_ahora.2;
        resumen.pedidos_clave = self.pedidos_clave;
        resumen.rtt_medio = (self.rtt_cuenta > 0).then(|| self.rtt_suma / self.rtt_cuenta);
        resumen.rtt_maximo = self.rtt_maximo;
        resumen.microfono_perdidos = self.mic_perdidos;
        tracing::info!(
            "xbox: network summary for this session: {} freezes over {} ms (longest gap {} ms), \
             loss {:.2}% (max {:.2}%), {} NACKs, {} PLIs, {} key frame requests, {} gaps hidden \
             ({} frames), RTT {}{}",
            resumen.congelones,
            CONGELON.as_millis(),
            resumen.hueco_maximo.as_millis(),
            100.0 * resumen.perdida_media,
            100.0 * resumen.perdida_maxima,
            resumen.nacks,
            resumen.plis,
            resumen.pedidos_clave,
            resumen.huecos_tapados,
            resumen.cuadros_ocultos,
            match (resumen.rtt_medio, resumen.rtt_maximo) {
                (Some(m), Some(x)) => format!("{} ms (max {} ms)", m.as_millis(), x.as_millis()),
                _ => "unknown".to_owned(),
            },
            if resumen.microfono > 0 {
                self.texto_microfono()
            } else {
                String::new()
            }
        );
    }
}

/// Paquete `ClientMetadata` del canal `input` (Greenlight `input/packet.ts`): tipo 8,
/// secuencia, tiempo en ms (f64) y la cantidad de toques (1).
fn metadatos_cliente(secuencia: u32, ms: f64) -> [u8; 15] {
    let mut p = [0u8; 15];
    p[0..2].copy_from_slice(&8u16.to_le_bytes());
    p[2..6].copy_from_slice(&secuencia.to_le_bytes());
    p[6..14].copy_from_slice(&ms.to_le_bytes());
    p[14] = 1;
    p
}

/// Un cuadro Annex-B trae SPS (7) o IDR (5).
pub fn es_clave(annexb: &[u8]) -> bool {
    annexb
        .windows(4)
        .any(|w| w[0] == 0 && w[1] == 0 && w[2] == 1 && matches!(w[3] & 0x1f, 5 | 7))
}

/// La IP de la placa de red que sale a internet (conectar un socket UDP no manda nada).
fn ip_local() -> Result<IpAddr> {
    let s = UdpSocket::bind("0.0.0.0:0").map_err(red)?;
    s.connect("8.8.8.8:53").map_err(red)?;
    let ip = s.local_addr().map_err(red)?.ip();
    if ip.is_unspecified() || ip.is_loopback() {
        return Err(Error::Red("no local network address".into()));
    }
    Ok(ip)
}

fn red(e: std::io::Error) -> Error {
    Error::Red(e.to_string())
}

/// Qué clase de dirección es, para el log sin la dirección misma.
fn clase_ip(ip: IpAddr) -> &'static str {
    match ip {
        IpAddr::V4(v4) if v4.is_private() => "private IPv4",
        IpAddr::V4(v4) if v4.is_link_local() => "link-local IPv4",
        IpAddr::V4(v4) if v4.is_loopback() => "loopback IPv4",
        IpAddr::V4(_) => "public IPv4",
        IpAddr::V6(v6) if v6.segments()[0] == 0x2001 && v6.segments()[1] == 0 => "Teredo IPv6",
        IpAddr::V6(v6) if v6.segments()[0] & 0xffc0 == 0xfe80 => "link-local IPv6",
        IpAddr::V6(v6) if v6.segments()[0] & 0xfe00 == 0xfc00 => "private IPv6",
        IpAddr::V6(v6) if v6.is_loopback() => "loopback IPv6",
        IpAddr::V6(_) => "IPv6",
    }
}

/// Los candidatos de la consola para el log, sin direcciones: cuántos hay de cada clase y si
/// alguno está en la misma red /24 que la PC (lo normal con la consola en casa).
/// `candidate:10`/`candidate:11` son los IPv4 sacados de la dirección Teredo
/// ([`sesion::con_teredo`]).
pub fn resumen_candidatos(propia: IpAddr, candidatos: &[String]) -> String {
    let mut clases: Vec<(String, usize)> = Vec::new();
    let mut misma_red = false;
    for c in candidatos {
        let campos: Vec<&str> = c.split_whitespace().collect();
        let Some(ip) = campos.get(4).and_then(|ip| ip.parse::<IpAddr>().ok()) else {
            continue;
        };
        let tipo = campos
            .iter()
            .position(|p| *p == "typ")
            .and_then(|i| campos.get(i + 1))
            .copied()
            .unwrap_or("?");
        let de_teredo = matches!(campos.first(), Some(&"candidate:10" | &"candidate:11"));
        let clase = format!(
            "{tipo} {}{}",
            clase_ip(ip),
            if de_teredo { " from Teredo" } else { "" }
        );
        match clases.iter_mut().find(|(k, _)| *k == clase) {
            Some((_, n)) => *n += 1,
            None => clases.push((clase, 1)),
        }
        if let (IpAddr::V4(a), IpAddr::V4(b)) = (propia, ip) {
            misma_red |= !de_teredo && a.octets()[..3] == b.octets()[..3];
        }
    }
    let lista: Vec<String> = clases.iter().map(|(k, n)| format!("{k} x{n}")).collect();
    format!(
        "{} candidates ({}); same /24 network as this PC: {}",
        candidatos.len(),
        lista.join(", "),
        if misma_red { "yes" } else { "no" }
    )
}

/// Resumen corto de una respuesta SDP para el log (sin credenciales ni direcciones):
/// `audio[opus/48000/2] video[H264/90000 4d0028] application ice-lite`.
pub fn resumen_sdp(sdp: &str) -> String {
    let mut partes: Vec<String> = Vec::new();
    let mut codecs: Vec<String> = Vec::new();
    let mut tipo = String::new();
    let cerrar = |tipo: &mut String, codecs: &mut Vec<String>, partes: &mut Vec<String>| {
        if !tipo.is_empty() {
            if codecs.is_empty() {
                partes.push(std::mem::take(tipo));
            } else {
                partes.push(format!("{}[{}]", std::mem::take(tipo), codecs.join(" ")));
            }
        }
        codecs.clear();
    };
    let mut ice_lite = false;
    for linea in sdp.lines().map(str::trim) {
        if let Some(m) = linea.strip_prefix("m=") {
            cerrar(&mut tipo, &mut codecs, &mut partes);
            tipo = m.split_whitespace().next().unwrap_or_default().to_owned();
        } else if let Some(r) = linea.strip_prefix("a=rtpmap:") {
            let codec = r.split_whitespace().nth(1).unwrap_or_default();
            if !codec.starts_with("rtx")
                && !codec.starts_with("red")
                && !codec.starts_with("ulpfec")
            {
                codecs.push(codec.to_owned());
            }
        } else if let Some(f) = linea.strip_prefix("a=fmtp:")
            && let Some(p) = f
                .split(';')
                .find_map(|p| p.trim().strip_prefix("profile-level-id="))
            && let Some(ultimo) = codecs.last_mut()
        {
            ultimo.push(' ');
            ultimo.push_str(p);
        } else if linea == "a=ice-lite" {
            ice_lite = true;
        }
    }
    cerrar(&mut tipo, &mut codecs, &mut partes);
    if ice_lite {
        partes.push("ice-lite".into());
    }
    partes.join(" ")
}

#[cfg(test)]
mod pruebas {
    use std::collections::VecDeque;
    use std::sync::atomic::AtomicU64;
    use std::sync::mpsc;

    use str0m::change::SdpOffer;
    use str0m::media::MediaTime;

    use super::*;

    fn drenar_falsa(rtc: &mut Rtc, socket: &UdpSocket, cola: &mut VecDeque<Event>) -> Instant {
        loop {
            match rtc.poll_output().unwrap() {
                Output::Timeout(t) => return t,
                Output::Transmit(t) => {
                    let _ = socket.send_to(&t.contents, t.destination);
                }
                Output::Event(e) => cola.push_back(e),
            }
        }
    }

    /// Lo que vio la consola falsa del lado del cliente.
    #[derive(Debug, Default)]
    struct Visto {
        saludo: bool,
        autorizacion: bool,
        metadatos: bool,
        configuracion: bool,
        enviados: u64,
        /// `gamepadChanged` con `wasAdded: true`: el del saludo y el del mando.
        mandos_agregados: u32,
        paquetes_mando: u32,
        /// Botones del primer paquete del mando.
        botones: Option<u16>,
        /// Ofertas nuevas (el micrófono) y cuántas `m=audio` traía la última.
        renegociaciones: u32,
        pistas_audio: usize,
        /// Paquetes de audio que llegaron del cliente (el micrófono).
        microfono: u64,
    }

    /// Lo que la consola falsa necesita para el micrófono: por dónde le llegan las ofertas
    /// nuevas y salen sus respuestas, y a quién avisar que ya oyó bastante.
    struct DelCliente {
        ofertas: mpsc::Receiver<String>,
        respuestas: mpsc::Sender<String>,
        /// Corta el stream con este micrófono y estos cuadros de video mandados.
        parar: Arc<AtomicBool>,
        microfono: u64,
        cuadros: u64,
    }

    /// Una «consola» con str0m: contesta el saludo y manda H.264 (un IDR cada 30 cuadros, que
    /// se parte en varios paquetes RTP) hasta que el cliente deja de hablar.
    fn consola_falsa(
        mut rtc: Rtc,
        socket: UdpSocket,
        direccion: SocketAddr,
        mut cola: VecDeque<Event>,
        cliente: DelCliente,
    ) -> Visto {
        let mut visto = Visto::default();
        let inicio = Instant::now();
        let mut video = None;
        let mut conectada = false;
        let mut canales: Vec<(ChannelId, String)> = Vec::new();
        let mut proximo = Instant::now();
        let mut ultimo_recibido = Instant::now();
        let mut buf = vec![0u8; 2000];
        let mut plazo = drenar_falsa(&mut rtc, &socket, &mut cola);
        let idr: Vec<u8> = [
            0, 0, 0, 1, 0x67, 0x4d, 0, 0x28, 0, 0, 0, 1, 0x68, 0xee, 0, 0, 0, 1, 0x65,
        ]
        .into_iter()
        .chain((0..4000u32).map(|i| (i % 251) as u8 | 1))
        .collect();
        let p: Vec<u8> = [0, 0, 0, 1, 0x41]
            .into_iter()
            .chain((0..700u32).map(|i| (i % 253) as u8 | 1))
            .collect();
        while inicio.elapsed() < Duration::from_secs(20) {
            if let Ok(oferta) = cliente.ofertas.try_recv() {
                visto.renegociaciones += 1;
                visto.pistas_audio = oferta.lines().filter(|l| l.starts_with("m=audio")).count();
                let respuesta = rtc
                    .sdp_api()
                    .accept_offer(SdpOffer::from_sdp_string(&oferta).unwrap())
                    .unwrap();
                cliente.respuestas.send(respuesta.to_sdp_string()).unwrap();
                plazo = drenar_falsa(&mut rtc, &socket, &mut cola);
            }
            if visto.microfono >= cliente.microfono && visto.enviados >= cliente.cuadros {
                cliente.parar.store(true, Ordering::Relaxed);
            }
            while let Some(ev) = cola.pop_front() {
                match ev {
                    Event::MediaAdded(m) if m.kind == MediaKind::Video => video = Some(m.mid),
                    // La consola no recibe video: es el micrófono.
                    Event::MediaData(_) => visto.microfono += 1,
                    Event::Connected => conectada = true,
                    Event::ChannelOpen(id, nombre) => canales.push((id, nombre)),
                    Event::ChannelData(d) => {
                        let nombre = canales
                            .iter()
                            .find(|(i, _)| *i == d.id)
                            .map(|(_, n)| n.as_str())
                            .unwrap_or_default();
                        match nombre {
                            "message" => {
                                let v: serde_json::Value = serde_json::from_slice(&d.data).unwrap();
                                if v["type"] == "Handshake" {
                                    visto.saludo = true;
                                    let ack = br#"{"type":"HandshakeAck","id":"x","cv":"0"}"#;
                                    rtc.channel(d.id).unwrap().write(false, ack).unwrap();
                                    plazo = drenar_falsa(&mut rtc, &socket, &mut cola);
                                } else if v["target"]
                                    == "/streaming/characteristics/dimensionschanged"
                                {
                                    visto.configuracion = true;
                                }
                            }
                            "control" => {
                                let v: serde_json::Value = serde_json::from_slice(&d.data).unwrap();
                                visto.autorizacion |= v["message"] == "authorizationRequest";
                                // El del saludo (true y false) llega antes que el del mando.
                                if v["message"] == "gamepadChanged" && v["wasAdded"] == true {
                                    visto.mandos_agregados += 1;
                                }
                            }
                            "input" if d.data.len() == mando::LARGO_PAQUETE && d.data[0] == 2 => {
                                visto.paquetes_mando += 1;
                                if visto.botones.is_none() {
                                    visto.botones =
                                        Some(u16::from_le_bytes([d.data[16], d.data[17]]));
                                    // Contesta con una vibración corta: 60 % y 100 %, 40 ms.
                                    let v = [128, 0, 0, 0, 60, 100, 0, 0, 40, 0, 0, 0, 0];
                                    rtc.channel(d.id).unwrap().write(true, &v).unwrap();
                                    plazo = drenar_falsa(&mut rtc, &socket, &mut cola);
                                }
                            }
                            "input" => visto.metadatos |= d.data.len() == 15 && d.data[0] == 8,
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
            if let (true, Some(mid)) = (conectada, video)
                && Instant::now() >= proximo
            {
                proximo = Instant::now() + Duration::from_millis(16);
                let datos = if visto.enviados % 30 == 0 {
                    idr.clone()
                } else {
                    p.clone()
                };
                let w = rtc.writer(mid).unwrap();
                let pt = w
                    .payload_params()
                    .find(|p| p.spec().codec == Codec::H264)
                    .unwrap()
                    .pt();
                let t = MediaTime::new(visto.enviados * 1500, Frequency::NINETY_KHZ);
                w.write(pt, Instant::now(), t, datos).unwrap();
                visto.enviados += 1;
                plazo = drenar_falsa(&mut rtc, &socket, &mut cola);
            }
            if visto.enviados > 0 && ultimo_recibido.elapsed() > Duration::from_secs(2) {
                break;
            }
            let espera = plazo
                .saturating_duration_since(Instant::now())
                .clamp(Duration::from_millis(1), Duration::from_millis(5));
            socket.set_read_timeout(Some(espera)).unwrap();
            let entrada = match socket.recv_from(&mut buf) {
                Ok((n, origen)) => {
                    ultimo_recibido = Instant::now();
                    Input::Receive(
                        Instant::now(),
                        Receive {
                            proto: Protocol::Udp,
                            source: origen,
                            destination: direccion,
                            contents: buf[..n].try_into().unwrap(),
                        },
                    )
                }
                Err(_) => Input::Timeout(Instant::now()),
            };
            rtc.handle_input(entrada).unwrap();
            plazo = drenar_falsa(&mut rtc, &socket, &mut cola);
        }
        visto
    }

    #[derive(Default)]
    struct Contador {
        cuadros: Vec<(usize, bool)>,
        etapas: Vec<Etapa>,
        vibraciones: Vec<(u8, u8)>,
        reintentos: u32,
    }

    impl Receptor for Contador {
        fn video(&mut self, annexb: &[u8], clave: bool) {
            self.cuadros.push((annexb.len(), clave));
        }
        fn audio(&mut self, _: &[u8]) {}
        fn etapa(&mut self, etapa: Etapa) {
            self.etapas.push(etapa);
        }
        fn vibrar(&mut self, izquierdo: u8, derecho: u8) {
            self.vibraciones.push((izquierdo, derecho));
        }
        fn reintentando(&mut self) {
            self.reintentos += 1;
        }
    }

    /// La respuesta con el audio solo de la consola al cliente (`sendonly`), como contestaría
    /// una consola que no espera micrófono: el micrófono tiene que pasar esa pista a `sendrecv`.
    fn audio_solo_de_ida(sdp: &str) -> String {
        let mut audio = false;
        let mut salida = String::new();
        for linea in sdp.split_inclusive("\r\n") {
            if linea.starts_with("m=") {
                audio = linea.starts_with("m=audio");
            }
            if audio && linea.trim_end() == "a=sendrecv" {
                salida.push_str("a=sendonly\r\n");
            } else {
                salida.push_str(linea);
            }
        }
        salida
    }

    /// Paquetes Opus inventados (CELT 48 kHz estéreo, 10 ms, 40 bytes, como los de la app)
    /// cada 10 ms hasta que se pide parar.
    fn hablar(opciones: &Opciones) -> std::thread::JoinHandle<()> {
        let (microfono, parar) = (opciones.microfono.clone(), opciones.parar.clone());
        std::thread::spawn(move || {
            let mut paquete = [0x55u8; 40];
            paquete[0] = (30 << 3) | 0b100;
            while !parar.load(Ordering::Relaxed) {
                microfono.enviar(&paquete);
                std::thread::sleep(Duration::from_millis(10));
            }
        })
    }

    #[test]
    fn conecta_con_una_consola_falsa() {
        let _serie = en_serie();
        let mut par = Par::nuevo().expect("needs a network adapter");
        let socket = UdpSocket::bind(SocketAddr::new(par.direccion.ip(), 0)).unwrap();
        let direccion = socket.local_addr().unwrap();
        let candidato = Candidate::host(direccion, "udp").unwrap();
        let mut cola = VecDeque::new();
        let mut rtc = RtcConfig::new().build(Instant::now());
        rtc.add_local_candidate(candidato.clone());
        drenar_falsa(&mut rtc, &socket, &mut cola);
        let oferta = SdpOffer::from_sdp_string(&par.oferta).unwrap();
        let respuesta = rtc.sdp_api().accept_offer(oferta).unwrap();
        drenar_falsa(&mut rtc, &socket, &mut cola);
        rtc.add_remote_candidate(par.local.clone());
        drenar_falsa(&mut rtc, &socket, &mut cola);

        par.aceptar(&audio_solo_de_ida(&respuesta.to_sdp_string()))
            .unwrap();
        par.remotos(&[candidato.to_sdp_string()]).unwrap();
        assert_eq!(
            par.rtc.media(par.audio).unwrap().direction(),
            Direction::RecvOnly
        );

        let opciones = Opciones::nuevas("es-MX");
        // La renegociación del micrófono va directo a la consola falsa.
        let (a_la_consola, ofertas) = mpsc::channel();
        let (respuestas, de_la_consola) = mpsc::channel::<String>();
        let de_la_consola = Arc::new(Mutex::new(de_la_consola));
        let renegociar = move |oferta: String| {
            a_la_consola.send(oferta).unwrap();
            let (listo, respuesta) = mpsc::channel();
            let de_la_consola = de_la_consola.clone();
            std::thread::spawn(move || {
                let r = de_la_consola
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(5));
                let _ = listo.send(r.map_err(|_| Error::Espera(Esperando::RespuestaSdp)));
            });
            respuesta
        };
        let cliente = DelCliente {
            ofertas,
            respuestas,
            parar: opciones.parar.clone(),
            microfono: 20,
            cuadros: 50,
        };
        let consola =
            std::thread::spawn(move || consola_falsa(rtc, socket, direccion, cola, cliente));

        // Con A apretado desde el principio: el primer paquete del mando ya lo lleva.
        opciones.mando.lock().unwrap().botones = mando::boton::A;
        let habla = hablar(&opciones);
        let mut contador = Contador::default();
        let resumen = par
            .bucle(Instant::now(), &opciones, &mut contador, &renegociar)
            .unwrap();
        let visto = consola.join().unwrap();
        habla.join().unwrap();

        // El micrófono: la misma pista de audio pasó a mandar, sin una nueva.
        assert_eq!(visto.renegociaciones, 1, "{visto:?}");
        assert_eq!(visto.pistas_audio, 1, "{visto:?}");
        assert!(visto.microfono >= 20, "{visto:?}");
        assert!(resumen.microfono >= visto.microfono, "{resumen:?}");

        assert!(visto.saludo, "{visto:?}");
        assert!(visto.autorizacion, "{visto:?}");
        assert!(visto.metadatos, "{visto:?}");
        assert!(visto.configuracion, "{visto:?}");
        assert_eq!(visto.mandos_agregados, 2, "{visto:?}");
        // El estado se repite aunque no cambie (50 cuadros a 16 ms son más de 700 ms).
        assert!(visto.paquetes_mando >= 3, "{visto:?}");
        assert_eq!(visto.botones, Some(mando::boton::A), "{visto:?}");
        // La vibración llega, y se apaga sola a los 40 ms.
        assert_eq!(contador.vibraciones, [(153, 255), (0, 0)]);
        assert_eq!(contador.etapas, [Etapa::Transmitiendo]);
        assert_eq!(resumen.fin, Fin::Pedido);
        assert!(resumen.cuadros >= 45, "{resumen:?}");
        assert!(resumen.claves >= 1, "{resumen:?}");
        // Los cuadros llegan enteros: el IDR de 4019 bytes iba partido en varios paquetes.
        let claves: Vec<_> = contador.cuadros.iter().filter(|(_, c)| *c).collect();
        assert!(claves.iter().all(|(n, _)| *n >= 4019), "{claves:?}");
        assert!(
            contador
                .cuadros
                .iter()
                .filter(|(_, c)| !c)
                .all(|(n, _)| *n >= 705)
        );
    }

    /// Lo que contesta el servidor falso de Xbox: la sesión pasa por `Provisioning` y
    /// `ReadyToConnect` (pide el token de transferencia) y la consola falsa hace el SDP y el ICE.
    struct XhomeFalso {
        estados: Vec<&'static str>,
        conectada: bool,
        a_la_consola: mpsc::Sender<String>,
        de_la_consola: mpsc::Receiver<String>,
        respuesta_sdp: Option<String>,
        /// Veces que `GET /sdp` repite la respuesta anterior después de una renegociación.
        repetir_anterior: u32,
        /// Ya llegó el candidato del cliente (`POST /ice`).
        ice_recibido: bool,
        candidato_consola: String,
    }

    impl XhomeFalso {
        fn responder(&mut self, p: &crate::falso::Pedido) -> (u16, String) {
            let ruta = p.ruta.trim_start_matches("/v5/sessions/home");
            match (p.metodo.as_str(), ruta) {
                ("POST", "/play") => (
                    200,
                    r#"{"sessionPath":"v5/sessions/home/SESION-DE-PRUEBA","sessionId":"x"}"#.into(),
                ),
                ("GET", "/SESION-DE-PRUEBA/state") => {
                    let estado = if self.conectada {
                        "Provisioned"
                    } else if self.estados.len() > 1 {
                        self.estados.remove(0)
                    } else {
                        self.estados[0]
                    };
                    (200, format!(r#"{{"state":"{estado}"}}"#))
                }
                ("POST", "/SESION-DE-PRUEBA/connect") => {
                    self.conectada = true;
                    (202, String::new())
                }
                ("POST", "/SESION-DE-PRUEBA/sdp") => {
                    let oferta = p.json()["sdp"].as_str().unwrap_or_default().to_owned();
                    self.a_la_consola.send(oferta).unwrap();
                    // En la renegociación del micrófono sigue dando la respuesta anterior
                    // hasta tener la nueva.
                    if p.json()["configuration"]["isMediaStreamsChatRenegotiation"] == true {
                        self.repetir_anterior = 1;
                    } else {
                        self.respuesta_sdp = None;
                    }
                    (202, String::new())
                }
                ("GET", "/SESION-DE-PRUEBA/sdp") => {
                    if self.repetir_anterior > 0 {
                        self.repetir_anterior -= 1;
                    } else if let Ok(nueva) =
                        self.de_la_consola.recv_timeout(Duration::from_secs(5))
                    {
                        self.respuesta_sdp = Some(nueva);
                    }
                    match &self.respuesta_sdp {
                        Some(sdp) => {
                            let interior =
                                json!({ "sdp": sdp, "sdpType": "answer", "status": "success" });
                            let cuerpo = json!({ "exchangeResponse": interior.to_string() });
                            (200, cuerpo.to_string())
                        }
                        None => (204, String::new()),
                    }
                }
                ("POST", "/SESION-DE-PRUEBA/ice") => {
                    let propio = p.json()["candidate"][0]["candidate"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned();
                    // La segunda vez (después del micrófono) es el mismo: la consola ya lo tiene.
                    if !self.ice_recibido {
                        self.ice_recibido = true;
                        self.a_la_consola.send(propio).unwrap();
                    }
                    (202, String::new())
                }
                ("GET", "/SESION-DE-PRUEBA/ice") => {
                    let lista = json!([
                        { "candidate": format!("a={} ", self.candidato_consola), "messageType": "iceCandidate", "sdpMLineIndex": "0", "sdpMid": "0" },
                        { "candidate": "a=end-of-candidates", "messageType": "iceCandidate", "sdpMLineIndex": "0", "sdpMid": "0" },
                    ]);
                    let cuerpo = json!({ "exchangeResponse": lista.to_string() });
                    (200, cuerpo.to_string())
                }
                ("POST", "/SESION-DE-PRUEBA/keepalive") | ("DELETE", "/SESION-DE-PRUEBA") => {
                    (200, "{}".into())
                }
                _ => (404, r#"{"code":"NotFound"}"#.into()),
            }
        }
    }

    /// La consola falsa del otro lado de la API: contesta la oferta que le pasa el servidor,
    /// recibe el candidato del cliente y después transmite como [`consola_falsa`].
    fn consola_por_la_api(
        socket: UdpSocket,
        direccion: SocketAddr,
        del_servidor: mpsc::Receiver<String>,
        al_servidor: mpsc::Sender<String>,
        parar: Arc<AtomicBool>,
    ) -> Visto {
        let mut cola = VecDeque::new();
        let mut rtc = RtcConfig::new().build(Instant::now());
        rtc.add_local_candidate(Candidate::host(direccion, "udp").unwrap());
        let oferta = del_servidor.recv_timeout(Duration::from_secs(30)).unwrap();
        let respuesta = rtc
            .sdp_api()
            .accept_offer(SdpOffer::from_sdp_string(&oferta).unwrap())
            .unwrap();
        al_servidor.send(respuesta.to_sdp_string()).unwrap();
        drenar_falsa(&mut rtc, &socket, &mut cola);
        let propio = del_servidor.recv_timeout(Duration::from_secs(30)).unwrap();
        rtc.add_remote_candidate(Candidate::from_sdp_string(&propio).unwrap());
        drenar_falsa(&mut rtc, &socket, &mut cola);
        let cliente = DelCliente {
            ofertas: del_servidor,
            respuestas: al_servidor,
            parar,
            microfono: 20,
            cuadros: 50,
        };
        consola_falsa(rtc, socket, direccion, cola, cliente)
    }

    fn token_de(servidor: &crate::falso::Servidor) -> TokenStream {
        TokenStream {
            gs_token: "gs-de-prueba".into(),
            base_uri: servidor.url.clone(),
            region: "Prueba".into(),
            segundos: 3600,
        }
    }

    #[test]
    fn conecta_por_la_api_con_una_consola_falsa() {
        let _serie = en_serie();
        let socket = UdpSocket::bind(SocketAddr::new(ip_local().unwrap(), 0)).unwrap();
        let direccion = socket.local_addr().unwrap();
        let (a_la_consola, del_servidor) = mpsc::channel();
        let (al_servidor, de_la_consola) = mpsc::channel();
        let mut xhome = XhomeFalso {
            estados: vec!["Provisioning", "Provisioning", "ReadyToConnect"],
            conectada: false,
            a_la_consola,
            de_la_consola,
            respuesta_sdp: None,
            repetir_anterior: 0,
            ice_recibido: false,
            candidato_consola: Candidate::host(direccion, "udp").unwrap().to_sdp_string(),
        };
        let servidor = crate::falso::Servidor::nuevo(move |p| xhome.responder(p));
        let opciones = Opciones::nuevas("es-MX");
        let parar = opciones.parar.clone();
        let consola = std::thread::spawn(move || {
            consola_por_la_api(socket, direccion, del_servidor, al_servidor, parar)
        });

        let habla = hablar(&opciones);
        let mut contador = Contador::default();
        let mut transferencias = 0;
        // Todo el log, también el de str0m hasta `trace`, con el tope que pone la app.
        let captura = Captura::default();
        let suscriptor = tracing_subscriber::fmt()
            .with_writer(captura.clone())
            .with_env_filter(format!("trace,{}", crate::LOG_TOPE.join(",")))
            .with_ansi(false)
            .finish();
        let resumen = tracing::subscriber::with_default(suscriptor, || {
            tracing::callsite::rebuild_interest_cache();
            transmitir_con(
                &token_de(&servidor),
                &mut || {
                    transferencias += 1;
                    Ok("transferencia-de-prueba".into())
                },
                "F4000000000000A1",
                &opciones,
                &mut contador,
            )
        })
        .unwrap();
        let visto = consola.join().unwrap();
        habla.join().unwrap();
        let log = captura.texto();
        if std::env::var_os("XBOX_VER_LOG").is_some() {
            println!("{log}");
        }

        assert_eq!(transferencias, 1);
        assert_eq!(
            contador.etapas,
            [
                Etapa::Sesion,
                Etapa::Consola,
                Etapa::Negociando,
                Etapa::Conectando,
                Etapa::Transmitiendo
            ]
        );
        assert!(resumen.cuadros >= 45, "{resumen:?}");
        assert!(resumen.conexion.is_some(), "{resumen:?}");
        assert!(visto.saludo && visto.configuracion, "{visto:?}");

        let pedidos = servidor.pedidos();
        let play = &pedidos[0];
        assert_eq!(
            (play.metodo.as_str(), play.ruta.as_str()),
            ("POST", "/v5/sessions/home/play")
        );
        assert_eq!(play.cabecera("Authorization"), Some("Bearer gs-de-prueba"));
        assert_eq!(play.json()["serverId"], "F4000000000000A1");
        assert_eq!(play.json()["settings"]["locale"], "es-MX");
        let connect = pedidos
            .iter()
            .find(|p| p.ruta.ends_with("/connect"))
            .unwrap();
        assert_eq!(connect.json()["userToken"], "transferencia-de-prueba");
        let oferta = pedidos
            .iter()
            .find(|p| p.metodo == "POST" && p.ruta.ends_with("/sdp"))
            .unwrap();
        assert_eq!(oferta.json()["messageType"], "offer");
        assert_eq!(oferta.json()["configuration"]["chat"]["maxVersion"], 1);
        // El micrófono: la consola contestó `sendrecv`, así que va en una pista de audio nueva,
        // con la oferta marcada como la de Greenlight.
        let chat = pedidos
            .iter()
            .filter(|p| p.metodo == "POST" && p.ruta.ends_with("/sdp"))
            .nth(1)
            .unwrap();
        assert_eq!(chat.json()["messageType"], "offer");
        assert_eq!(
            chat.json()["configuration"]["isMediaStreamsChatRenegotiation"],
            true
        );
        // La primera respuesta después de la oferta era la vieja: se ignoró y se volvió a
        // preguntar.
        let despues = pedidos
            .iter()
            .skip_while(|p| !std::ptr::eq(*p, chat))
            .filter(|p| p.metodo == "GET" && p.ruta.ends_with("/sdp"))
            .count();
        assert_eq!(despues, 2);
        // Y vuelve a mandar el ICE: sin eso el servidor rechaza `/keepalive`.
        assert!(
            pedidos
                .iter()
                .skip_while(|p| !std::ptr::eq(*p, chat))
                .any(|p| p.metodo == "POST" && p.ruta.ends_with("/ice")),
            "{pedidos:?}"
        );
        assert_eq!(visto.renegociaciones, 1, "{visto:?}");
        assert_eq!(visto.pistas_audio, 2, "{visto:?}");
        assert!(visto.microfono >= 20, "{visto:?}");
        assert!(resumen.microfono >= visto.microfono, "{resumen:?}");
        // Al terminar se cierra la sesión en el servidor.
        let ultimo = pedidos.last().unwrap();
        assert_eq!(
            (ultimo.metodo.as_str(), ultimo.ruta.as_str()),
            ("DELETE", "/v5/sessions/home/SESION-DE-PRUEBA")
        );

        // El log cuenta cada paso con su tiempo…
        for paso in [
            "step 1/5 (session request) done in",
            "console state Provisioning after",
            "console state ReadyToConnect after",
            "transfer token sent in",
            "step 2/5 (console ready) done in",
            "SDP answer in",
            "same /24 network as this PC: yes",
            "first UDP packet from the console (private IPv4)",
            "WebRTC connected (ICE and DTLS) after",
            "step 5/5 (first video frame)",
            "microphone: renegotiating (new audio track)",
            "microphone SDP answer in",
            "microphone on",
            "network summary for this session:",
            "stream ended (Pedido)",
            "session closed on the server",
        ] {
            assert!(log.contains(paso), "falta «{paso}» en el log:\n{log}");
        }
        // …y nunca tokens, ids, direcciones ni credenciales ICE, ni siquiera en `trace` (la
        // vibración es de lo poco que va ahí).
        assert!(
            log.contains("TRACE chiaki_xbox::stream: xbox: vibration"),
            "{log}"
        );
        let ice_pwd = oferta.json()["sdp"]
            .as_str()
            .unwrap()
            .lines()
            .find_map(|l| l.trim().strip_prefix("a=ice-pwd:"))
            .unwrap()
            .to_owned();
        let ip = direccion.ip().to_string();
        for secreto in [
            "gs-de-prueba",
            "transferencia-de-prueba",
            "F4000000000000A1",
            ice_pwd.as_str(),
            ip.as_str(),
        ] {
            assert!(
                !log.contains(secreto),
                "«{secreto}» quedó en el log:\n{log}"
            );
        }
    }

    /// Las pruebas que corren el stream van de a una: `tracing` guarda por proceso si a alguien
    /// le interesa cada línea del log, y otra prueba en paralelo (sin captura) la apagaría para
    /// la que revisa el log.
    fn en_serie() -> std::sync::MutexGuard<'static, ()> {
        static SERIE: Mutex<()> = Mutex::new(());
        SERIE.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Junta en memoria lo que escribe `tracing`.
    #[derive(Clone, Default)]
    struct Captura(Arc<Mutex<Vec<u8>>>);

    impl Captura {
        fn texto(&self) -> String {
            String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
        }
    }

    impl std::io::Write for Captura {
        fn write(&mut self, datos: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(datos);
            Ok(datos.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Captura {
        type Writer = Captura;

        fn make_writer(&'a self) -> Captura {
            self.clone()
        }
    }

    #[test]
    fn si_la_sesion_falla_se_sabe_por_que() {
        let _serie = en_serie();
        let servidor = crate::falso::Servidor::nuevo(|p| {
            match p.ruta.as_str() {
            "/v5/sessions/home/play" => (200, r#"{"sessionPath":"v5/sessions/home/S1"}"#.into()),
            "/v5/sessions/home/S1/state" => (
                200,
                r#"{"state":"Failed","errorDetails":{"code":"NoPlayableConsole","message":"The console is off"}}"#
                    .into(),
            ),
            _ => (200, "{}".into()),
        }
        });
        let opciones = Opciones::nuevas("en-US");
        let mut contador = Contador::default();
        let error = transmitir_con(
            &token_de(&servidor),
            &mut || panic!("no hace falta el token de transferencia"),
            "F4000000000000A1",
            &opciones,
            &mut contador,
        )
        .unwrap_err();
        assert!(
            matches!(&error, Error::Sesion(m) if m == "NoPlayableConsole The console is off"),
            "{error:?}"
        );
        assert_eq!(contador.etapas, [Etapa::Sesion, Etapa::Consola]);
        assert_eq!(contador.reintentos, 0, "otro motivo: no se reintenta");
        // Aunque falle, la sesión se cierra en el servidor.
        assert_eq!(servidor.pedidos().last().unwrap().metodo, "DELETE");
    }

    /// Lo que contestó el servidor de verdad con una Xbox One S recién despertada.
    const NO_SE_ANOTO: &str = r#"{"state":"Failed","errorDetails":{"code":"ProvisioningTimedOut","message":"Agent : ServerNeverRegistered : Server never registered with service : State WaitingForServerToRegister"}}"#;

    /// Servidor xHome con sesiones numeradas (S1, S2…) cuyo `/state` contesta `estado(n)`.
    fn con_sesiones(
        estado: impl Fn(u64) -> &'static str + Send + 'static,
    ) -> (crate::falso::Servidor, Arc<AtomicU64>) {
        let sesiones = Arc::new(AtomicU64::new(0));
        let contadas = Arc::clone(&sesiones);
        let servidor = crate::falso::Servidor::nuevo(move |p| {
            if p.ruta == "/v5/sessions/home/play" {
                let n = contadas.fetch_add(1, Ordering::Relaxed) + 1;
                return (200, format!(r#"{{"sessionPath":"v5/sessions/home/S{n}"}}"#));
            }
            let n = p
                .ruta
                .strip_prefix("/v5/sessions/home/S")
                .and_then(|r| r.strip_suffix("/state"))
                .and_then(|n| n.parse().ok());
            match n {
                Some(n) => (200, estado(n).into()),
                // Sin SDP: el stream falla enseguida después del paso 2.
                None if p.metodo == "DELETE" => (200, "{}".into()),
                None => (404, r#"{"code":"NotFound"}"#.into()),
            }
        });
        (servidor, sesiones)
    }

    /// Método y ruta de los pedidos que no son `GET`.
    fn sin_get(servidor: &crate::falso::Servidor) -> Vec<String> {
        servidor
            .pedidos()
            .into_iter()
            .filter(|p| p.metodo != "GET")
            .map(|p| format!("{} {}", p.metodo, p.ruta))
            .collect()
    }

    #[test]
    fn si_la_consola_no_llego_a_prepararse_pide_otra_sesion_una_sola_vez() {
        let _serie = en_serie();
        // Las dos sesiones fallan igual: se ve que no reintenta más de una vez.
        let (servidor, sesiones) = con_sesiones(|_| NO_SE_ANOTO);
        let opciones = Opciones::nuevas("en-US");
        let mut contador = Contador::default();
        let error = transmitir_con(
            &token_de(&servidor),
            &mut || panic!("no hace falta el token de transferencia"),
            "F4000000000000A1",
            &opciones,
            &mut contador,
        )
        .unwrap_err();
        assert!(no_se_preparo(&error), "{error:?}");
        assert_eq!(sesiones.load(Ordering::Relaxed), 2);
        assert_eq!(contador.reintentos, 1);
        // Cada sesión se cierra en el servidor, la primera antes de pedir la segunda.
        assert_eq!(
            sin_get(&servidor),
            [
                "POST /v5/sessions/home/play",
                "DELETE /v5/sessions/home/S1",
                "POST /v5/sessions/home/play",
                "DELETE /v5/sessions/home/S2",
            ]
        );
    }

    #[test]
    fn el_reintento_sigue_con_la_segunda_sesion() {
        let _serie = en_serie();
        // S1 no se anota; S2 queda lista y el stream sigue con ella (acá falla después, en el
        // SDP, porque el servidor falso no contesta: basta para ver que siguió con S2).
        let (servidor, sesiones) = con_sesiones(|n| {
            if n == 1 {
                NO_SE_ANOTO
            } else {
                r#"{"state":"Provisioned"}"#
            }
        });
        let opciones = Opciones::nuevas("en-US");
        let mut contador = Contador::default();
        let _ = transmitir_con(
            &token_de(&servidor),
            &mut || panic!("no hace falta el token de transferencia"),
            "F4000000000000A1",
            &opciones,
            &mut contador,
        );
        assert_eq!(sesiones.load(Ordering::Relaxed), 2);
        assert_eq!(contador.reintentos, 1);
        assert!(
            contador.etapas.contains(&Etapa::Negociando),
            "{:?}",
            contador.etapas
        );
        let pedidos = sin_get(&servidor);
        assert!(
            pedidos.contains(&"POST /v5/sessions/home/S2/sdp".to_owned()),
            "{pedidos:?}"
        );
        assert!(
            !pedidos
                .iter()
                .any(|p| p.starts_with("POST /v5/sessions/home/S1/sdp"))
        );
    }

    #[test]
    fn solo_se_reintenta_si_la_consola_no_se_anoto() {
        let fallo = |m: &str| Error::Sesion(m.into());
        assert!(no_se_preparo(&fallo(
            "ProvisioningTimedOut Agent : ServerNeverRegistered : Server never registered \
             with service : State WaitingForServerToRegister"
        )));
        assert!(!no_se_preparo(&fallo(
            "NoPlayableConsole The console is off"
        )));
        assert!(!no_se_preparo(&fallo("ProvisioningTimedOut")));
        assert!(!no_se_preparo(&Error::Espera(Esperando::Consola)));
    }

    #[test]
    fn duracion_de_los_paquetes_opus() {
        // CELT 10 ms estéreo, un cuadro (los del micrófono de la app).
        assert_eq!(muestras_opus(&[(30 << 3) | 0b100, 0]), Some(480));
        // SILK 20 ms, dos cuadros iguales.
        assert_eq!(muestras_opus(&[(1 << 3) | 1, 0]), Some(1920));
        // Híbrido FB 20 ms, dos cuadros distintos.
        assert_eq!(muestras_opus(&[(15 << 3) | 2, 0]), Some(1920));
        // CELT 2,5 ms con la cantidad en el segundo byte (3 cuadros).
        assert_eq!(muestras_opus(&[(16 << 3) | 3, 3]), Some(360));
        // SILK 60 ms.
        assert_eq!(muestras_opus(&[3 << 3]), Some(2880));
        assert_eq!(muestras_opus(&[]), None);
        assert_eq!(muestras_opus(&[(16 << 3) | 3]), None);
        assert_eq!(muestras_opus(&[(16 << 3) | 3, 0]), None);
    }

    #[test]
    fn la_red_cuenta_congelones_perdida_y_el_microfono() {
        use str0m::rtp::SeqNo;
        use str0m::stats::RemoteIngressStats;

        // Loguea lo mismo que la prueba por la API, que revisa su log: no a la vez.
        let _serie = en_serie();
        let mut red = Red::nueva(Instant::now());
        red.cuadro(5000, true);
        std::thread::sleep(CONGELON + Duration::from_millis(50));
        red.cuadro(100, false);
        red.cuadro(100, false);
        let par = |perdida: f32, rtt_ms: u64| PeerStats {
            peer_bytes_rx: 0,
            peer_bytes_tx: 0,
            bytes_rx: 0,
            bytes_tx: 0,
            timestamp: Instant::now(),
            bwe_tx: None,
            egress_loss_fraction: None,
            ingress_loss_fraction: Some(perdida),
            rtt: Some(Duration::from_millis(rtt_ms)),
            selected_candidate_pair: None,
        };
        red.par(&par(0.01, 10));
        red.par(&par(0.03, 30));
        // Sin informe de la consola todavía y después con uno.
        let mut salida = MediaEgressStats {
            mid: Mid::from("3"),
            rid: None,
            bytes: 0,
            packets: 50,
            firs: 0,
            plis: 0,
            nacks: 0,
            rtt: None,
            loss: None,
            timestamp: Instant::now(),
            remote: None,
        };
        red.microfono(&salida);
        assert!(
            red.texto_microfono()
                .contains("no report from the console yet")
        );
        salida.packets = 120;
        salida.remote = Some(RemoteIngressStats {
            jitter: 0,
            maximum_sequence_number: SeqNo::from(120u64),
            packets_lost: 2,
        });
        red.microfono(&salida);
        assert!(
            red.texto_microfono()
                .contains("120 packets sent, the console got them (2 lost)")
        );
        red.informar(true);
        // La ventana empezó de nuevo, el total de la sesión sigue.
        assert_eq!((red.cuadros, red.congelones), (0, 0));

        let mut resumen = Resumen {
            microfono: 120,
            ..Resumen::default()
        };
        red.terminar(&mut resumen);
        assert_eq!(resumen.congelones, 1);
        assert!(resumen.hueco_maximo > CONGELON, "{resumen:?}");
        assert!((resumen.perdida_media - 0.02).abs() < 1e-6, "{resumen:?}");
        assert!((resumen.perdida_maxima - 0.03).abs() < 1e-6, "{resumen:?}");
        assert_eq!(resumen.rtt_medio, Some(Duration::from_millis(20)));
        assert_eq!(resumen.rtt_maximo, Some(Duration::from_millis(30)));
        assert_eq!(resumen.microfono_perdidos, Some(2));
    }

    #[test]
    fn el_microfono_guarda_poco() {
        let mic = Microfono::default();
        assert!(!mic.hay());
        for i in 0..25u8 {
            mic.enviar(&[i]);
        }
        let cola = mic.sacar();
        assert_eq!(cola.len(), MIC_MAXIMO);
        // Se quedan los últimos.
        assert_eq!(cola.front().unwrap(), &[15]);
        assert_eq!(cola.back().unwrap(), &[24]);
        assert!(!mic.hay());
    }

    #[test]
    fn la_oferta_trae_lo_que_pide_la_consola() {
        let par = Par::nuevo().expect("needs a network adapter");
        let o = &par.oferta;
        assert!(o.contains("m=audio"), "{o}");
        assert!(o.contains("m=video"), "{o}");
        assert!(o.contains("m=application"), "{o}");
        assert!(o.contains("a=recvonly"), "{o}");
        assert!(o.contains("a=sendrecv"), "{o}");
        assert!(o.contains("H264/90000"), "{o}");
        assert!(o.contains("profile-level-id=4d001f"), "{o}");
        assert!(o.contains("opus/48000/2"), "{o}");
        assert!(o.contains("stereo=1"), "{o}");
        // Main primero: es el que prefiere Greenlight.
        let main = o.find("profile-level-id=4d001f").unwrap();
        let base = o.find("profile-level-id=42001f").unwrap();
        assert!(main < base);
        // El candidato propio se puede leer de vuelta.
        let c = CandidatoIce::propio(par.local.to_sdp_string());
        assert!(Candidate::from_sdp_string(c.sdp().unwrap()).is_ok());
    }

    #[test]
    fn acepta_los_candidatos_de_la_consola_con_teredo() {
        for texto in [
            "candidate:1 1 UDP 100 192.168.1.20 9002 typ host",
            "candidate:10 1 UDP 1 192.168.1.8 9002 typ host",
            "candidate:2 1 UDP 1 2001:0:338c:24f4:3c6b:3a63:3f57:fef7 9002 typ host",
        ] {
            assert!(Candidate::from_sdp_string(texto).is_ok(), "{texto}");
        }
    }

    #[test]
    fn reconoce_los_cuadros_clave() {
        let idr = [
            0, 0, 0, 1, 0x67, 1, 2, 0, 0, 0, 1, 0x68, 3, 0, 0, 1, 0x65, 9,
        ];
        let p = [0, 0, 0, 1, 0x41, 9, 9, 9];
        assert!(es_clave(&idr));
        assert!(!es_clave(&p));
        assert!(!es_clave(&[]));
    }

    #[test]
    fn metadatos_como_greenlight() {
        let p = metadatos_cliente(0, 1234.5);
        assert_eq!(p.len(), 15);
        assert_eq!(u16::from_le_bytes([p[0], p[1]]), 8);
        assert_eq!(&p[2..6], &[0, 0, 0, 0]);
        assert_eq!(f64::from_le_bytes(p[6..14].try_into().unwrap()), 1234.5);
        assert_eq!(p[14], 1);
    }

    #[test]
    fn ids_con_forma_de_uuid() {
        let a = id_nuevo();
        let b = id_nuevo();
        assert_ne!(a, b);
        assert_eq!(a.len(), 36);
        assert_eq!(&a[14..15], "4");
        assert!(matches!(&a[19..20], "8" | "9" | "a" | "b"));
    }

    #[test]
    fn resume_los_candidatos_sin_direcciones() {
        let candidatos = sesion::con_teredo(&[
            CandidatoIce::propio("candidate:1 1 UDP 100 192.168.1.20 9002 typ host".into()),
            CandidatoIce::propio(
                "candidate:2 1 UDP 1 2001:0:338c:24f4:3c6b:3a63:3f57:fef7 9002 typ host".into(),
            ),
        ]);
        let propia: IpAddr = "192.168.1.5".parse().unwrap();
        let r = resumen_candidatos(propia, &candidatos);
        assert_eq!(
            r,
            "4 candidates (host private IPv4 x1, host private IPv4 from Teredo x2, \
             host Teredo IPv6 x1); same /24 network as this PC: yes"
        );
        for dato in ["192.168", "2001:", "9002"] {
            assert!(!r.contains(dato), "{r}");
        }
        // Otra red: la consola no está en la misma /24.
        let otra: IpAddr = "10.0.0.7".parse().unwrap();
        assert!(resumen_candidatos(otra, &candidatos).ends_with("this PC: no"));
        assert_eq!(
            resumen_candidatos(otra, &[]),
            "0 candidates (); same /24 network as this PC: no"
        );
    }

    #[test]
    fn clases_de_direcciones() {
        let clase = |t: &str| clase_ip(t.parse().unwrap());
        assert_eq!(clase("10.1.2.3"), "private IPv4");
        assert_eq!(clase("169.254.1.1"), "link-local IPv4");
        assert_eq!(clase("8.8.4.4"), "public IPv4");
        assert_eq!(clase("2001:0:4136:e378:8000:63bf:3fff:fdd2"), "Teredo IPv6");
        assert_eq!(clase("fe80::1"), "link-local IPv6");
        assert_eq!(clase("fd00::1"), "private IPv6");
        assert_eq!(clase("2a00:1450::1"), "IPv6");
    }

    #[test]
    fn resume_la_respuesta_sin_datos_privados() {
        let sdp = "v=0\r\no=- 1 2 IN IP4 10.0.0.2\r\na=ice-lite\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\na=ice-pwd:secreto\r\na=rtpmap:111 opus/48000/2\r\nm=video 9 UDP/TLS/RTP/SAVPF 102 103\r\na=rtpmap:102 H264/90000\r\na=fmtp:102 level-asymmetry-allowed=1;packetization-mode=1;profile-level-id=4d0028\r\na=rtpmap:103 rtx/90000\r\nm=application 9 UDP/DTLS/SCTP webrtc-datachannel\r\n";
        let r = resumen_sdp(sdp);
        assert_eq!(
            r,
            "audio[opus/48000/2] video[H264/90000 4d0028] application ice-lite"
        );
        assert!(!r.contains("secreto") && !r.contains("10.0.0.2"));
    }
}
