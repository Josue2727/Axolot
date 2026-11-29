//! Sesión de Xbox Remote Play con una consola (`/v5/sessions/home`), como `xcloudapi.ts` y
//! `streammanager.ts` de Greenlight.
//!
//! Orden: [`iniciar`] → [`Sesion::estado`] hasta `ReadyToConnect` → [`Sesion::conectar`] con el
//! token de transferencia → `Provisioned` → oferta SDP → respuesta → candidatos ICE de los dos
//! lados → [`Sesion::mantener`] cada 30 s → [`Sesion::cerrar`].

use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::api::INFO_DISPOSITIVO;
use crate::cuenta::TokenStream;
use crate::http::{self, Respuesta};
use crate::{Error, Esperando, Result};

/// Cada cuánto preguntar el estado mientras la consola se prepara (paso 2, de 1 a 20 s;
/// Greenlight: 1 s). Con la conexión reusada cada pedido es un viaje de ida y vuelta.
const SONDEO_ESTADO: Duration = Duration::from_millis(500);
/// Cada cuánto preguntar por la respuesta SDP/ICE (Greenlight: 750 ms). Suele estar lista al
/// primer pedido; si no, llega en unos cientos de ms y son pocos pedidos.
const SONDEO_RESPUESTA: Duration = Duration::from_millis(250);

/// Una sesión abierta en el servidor de Xbox. `Debug` no muestra el token.
#[derive(Clone)]
pub struct Sesion {
    pub id: String,
    /// `https://<región>.core.gssv-play-prodxhome.xboxlive.com/v5/sessions/home/<id>`.
    url: String,
    autorizacion: String,
}

impl std::fmt::Debug for Sesion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sesion")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// Estado de la sesión según `/state`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Estado {
    /// `Provisioning`: la consola se está preparando (o despertando).
    Preparando,
    /// `ReadyToConnect`: falta mandar el token de transferencia ([`Sesion::conectar`]).
    ListaParaConectar,
    /// `Provisioned`: ya se puede negociar el WebRTC.
    Lista,
    /// `WaitingForResources`: en cola (en xHome casi nunca pasa).
    EnCola,
    /// `Failed`, con el código y el mensaje del servidor.
    Fallo(String),
    Otro(String),
}

impl Estado {
    /// El nombre del servidor, para el log (sin el motivo de `Failed`, que va en el error).
    pub fn nombre(&self) -> &str {
        match self {
            Estado::Preparando => "Provisioning",
            Estado::ListaParaConectar => "ReadyToConnect",
            Estado::Lista => "Provisioned",
            Estado::EnCola => "WaitingForResources",
            Estado::Fallo(_) => "Failed",
            Estado::Otro(s) => s,
        }
    }
}

/// Un candidato ICE como lo intercambia la API (`a=candidate:…` o `candidate:…`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CandidatoIce {
    pub candidate: String,
    #[serde(default, deserialize_with = "texto_o_numero")]
    pub sdp_m_line_index: String,
    #[serde(default)]
    pub sdp_mid: String,
}

/// La consola manda `sdpMLineIndex` como texto; el navegador, como número.
fn texto_o_numero<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<String, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::String(s) => s,
        serde_json::Value::Number(n) => n.to_string(),
        _ => String::new(),
    })
}

impl CandidatoIce {
    /// Un candidato propio para mandar a la consola (formato del navegador, sin `a=`).
    pub fn propio(sdp: String) -> Self {
        CandidatoIce {
            candidate: sdp,
            sdp_m_line_index: "0".into(),
            sdp_mid: "0".into(),
        }
    }

    /// El texto `candidate:…` sin el `a=` que pone la consola; `None` para `end-of-candidates`.
    pub fn sdp(&self) -> Option<&str> {
        let c = self.candidate.trim();
        let c = c.strip_prefix("a=").unwrap_or(c);
        c.starts_with("candidate:").then_some(c)
    }
}

/// Abre una sesión de Remote Play con la consola `consola` (su `serverId`).
pub fn iniciar(token: &TokenStream, consola: &str, idioma: &str) -> Result<Sesion> {
    let autorizacion = format!("Bearer {}", token.gs_token);
    let cuerpo = json!({
        "titleId": "",
        "systemUpdateGroup": "",
        "clientSessionId": "",
        "settings": {
            "nanoVersion": "V3;WebrtcTransport.dll",
            "enableTextToSpeech": false,
            "highContrast": 0,
            "locale": idioma,
            "useIceConnection": false,
            "timezoneOffsetMinutes": 0,
            "sdkType": "web",
            "osName": "windows",
        },
        "serverId": consola,
        "fallbackRegionNames": [],
    });
    let url = format!("{}/v5/sessions/home/play", token.base_uri);
    let cabeceras = [
        ("X-Gssv-Client", "XboxComBrowser"),
        ("X-MS-Device-Info", INFO_DISPOSITIVO),
        ("Authorization", autorizacion.as_str()),
    ];
    let r = http::post_json(&url, &cabeceras, &cuerpo, "start session")?;
    revisar(&r)?;
    let id = id_de_la_ruta(&r)?;
    Ok(Sesion {
        url: format!("{}/v5/sessions/home/{id}", token.base_uri),
        id,
        autorizacion,
    })
}

/// `sessionPath` es `v5/sessions/home/<id>`: el id es el último tramo.
fn id_de_la_ruta(r: &Respuesta) -> Result<String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Play {
        session_path: String,
    }
    let play: Play = r.json()?;
    play.session_path
        .rsplit('/')
        .find(|t| !t.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| Error::Formato("empty sessionPath".into()))
}

fn revisar(r: &Respuesta) -> Result<()> {
    match r.codigo {
        200..=299 => Ok(()),
        401 | 403 => Err(Error::Vencido),
        _ => Err(r.error()),
    }
}

impl Sesion {
    fn cabeceras(&self) -> [(&str, &str); 2] {
        [
            ("X-Gssv-Client", "XboxComBrowser"),
            ("Authorization", self.autorizacion.as_str()),
        ]
    }

    fn get(&self, ruta: &str, que: &str) -> Result<Respuesta> {
        let r = http::get(&format!("{}{ruta}", self.url), &self.cabeceras(), que)?;
        revisar(&r)?;
        Ok(r)
    }

    fn post(&self, ruta: &str, cuerpo: &serde_json::Value, que: &str) -> Result<Respuesta> {
        let r = http::post_json(
            &format!("{}{ruta}", self.url),
            &self.cabeceras(),
            cuerpo,
            que,
        )?;
        revisar(&r)?;
        Ok(r)
    }

    /// Estado actual (`GET /state`).
    pub fn estado(&self) -> Result<Estado> {
        leer_estado(&self.get("/state", "session state")?.cuerpo)
    }

    /// Espera a que la consola esté lista; manda el token de transferencia cuando lo pide.
    /// `token_transferencia` se llama una sola vez y solo si hace falta.
    pub fn esperar_lista(
        &self,
        plazo: Duration,
        mut token_transferencia: impl FnMut() -> Result<String>,
        parar: &dyn Fn() -> bool,
    ) -> Result<()> {
        let inicio = Instant::now();
        let fin = inicio + plazo;
        let mut conectada = false;
        let mut anterior: Option<Estado> = None;
        loop {
            let estado = self.estado()?;
            if anterior.as_ref() != Some(&estado) {
                // Solo los cambios: el sondeo pregunta cada 500 ms.
                tracing::info!(
                    "xbox: console state {} after {} ms",
                    estado.nombre(),
                    inicio.elapsed().as_millis()
                );
                anterior = Some(estado.clone());
            }
            match estado {
                Estado::Lista => return Ok(()),
                Estado::ListaParaConectar if !conectada => {
                    let t = Instant::now();
                    let token = token_transferencia().inspect_err(|e| {
                        tracing::warn!("xbox: the transfer token failed: {e}");
                    })?;
                    self.conectar(&token)?;
                    conectada = true;
                    tracing::info!(
                        "xbox: transfer token sent in {} ms",
                        t.elapsed().as_millis()
                    );
                }
                Estado::Fallo(motivo) => return Err(Error::Sesion(motivo)),
                _ => {}
            }
            if parar() {
                return Err(Error::Cancelado);
            }
            if Instant::now() > fin {
                tracing::warn!(
                    "xbox: the console never got ready (last state {})",
                    anterior.as_ref().map_or("none", Estado::nombre)
                );
                return Err(Error::Espera(Esperando::Consola));
            }
            std::thread::sleep(SONDEO_ESTADO);
        }
    }

    /// Manda el token de transferencia (`POST /connect`), lo que pide `ReadyToConnect`.
    pub fn conectar(&self, token_transferencia: &str) -> Result<()> {
        self.post(
            "/connect",
            &json!({ "userToken": token_transferencia }),
            "session connect",
        )
        .map(drop)
    }

    /// Manda la oferta SDP y espera la respuesta de la consola.
    pub fn negociar_sdp(&self, oferta: &str, plazo: Duration) -> Result<String> {
        let cuerpo = json!({
            "messageType": "offer",
            "sdp": oferta,
            "configuration": {
                "chatConfiguration": {
                    "bytesPerSample": 2,
                    "expectedClipDurationMs": 20,
                    "format": { "codec": "opus", "container": "webm" },
                    "numChannels": 1,
                    "sampleFrequencyHz": 24000,
                },
                "chat": { "minVersion": 1, "maxVersion": 1 },
                "control": { "minVersion": 1, "maxVersion": 3 },
                "input": { "minVersion": 1, "maxVersion": 8 },
                "message": { "minVersion": 1, "maxVersion": 1 },
            },
        });
        self.post("/sdp", &cuerpo, "SDP offer")?;
        let cuerpo = self.esperar_intercambio("/sdp", "SDP answer", plazo)?;
        leer_respuesta_sdp(&cuerpo)
    }

    /// Renegocia para mandar el micrófono, como Greenlight al agregar la pista con `addTrack`:
    /// la oferta nueva va a `/sdp` con `isMediaStreamsChatRenegotiation` y la respuesta llega
    /// por el mismo `GET /sdp`, que mientras tanto puede repetir la anterior (`anterior`).
    pub fn renegociar_chat(&self, oferta: &str, anterior: &str, plazo: Duration) -> Result<String> {
        let cuerpo = json!({
            "messageType": "offer",
            "sdp": oferta,
            "configuration": { "isMediaStreamsChatRenegotiation": true },
        });
        self.post("/sdp", &cuerpo, "chat SDP offer")?;
        let fin = Instant::now() + plazo;
        loop {
            let r = self.get("/sdp", "chat SDP answer")?;
            if r.codigo != 204 && !r.cuerpo.trim().is_empty() {
                let respuesta = leer_respuesta_sdp(&r.cuerpo)?;
                if respuesta != anterior {
                    return Ok(respuesta);
                }
            }
            if Instant::now() > fin {
                return Err(Error::Espera(Esperando::RespuestaSdp));
            }
            std::thread::sleep(SONDEO_RESPUESTA);
        }
    }

    /// Manda los candidatos propios y devuelve los de la consola (con los IPv4 de Teredo).
    pub fn negociar_ice(&self, propios: &[CandidatoIce], plazo: Duration) -> Result<Vec<String>> {
        let cuerpo = json!({ "messageType": "iceCandidate", "candidate": propios });
        self.post("/ice", &cuerpo, "ICE candidates")?;
        let cuerpo = self.esperar_intercambio("/ice", "console ICE", plazo)?;
        Ok(con_teredo(&leer_candidatos(&cuerpo)?))
    }

    /// `GET` que responde 204 mientras la consola no contestó.
    fn esperar_intercambio(&self, ruta: &str, que: &str, plazo: Duration) -> Result<String> {
        let fin = Instant::now() + plazo;
        loop {
            let r = self.get(ruta, que)?;
            if r.codigo != 204 && !r.cuerpo.trim().is_empty() {
                return Ok(r.cuerpo);
            }
            if Instant::now() > fin {
                return Err(Error::Espera(if ruta == "/sdp" {
                    Esperando::RespuestaSdp
                } else {
                    Esperando::CandidatosIce
                }));
            }
            std::thread::sleep(SONDEO_RESPUESTA);
        }
    }

    /// Avisa que el cliente sigue ahí (`POST /keepalive`, cada 30 s).
    pub fn mantener(&self) -> Result<()> {
        self.post("/keepalive", &json!({}), "keepalive").map(drop)
    }

    /// Cierra la sesión (`DELETE`): la consola deja de transmitir.
    pub fn cerrar(&self) -> Result<()> {
        let r = http::delete(&self.url, &self.cabeceras(), "close session")?;
        match r.codigo {
            200..=299 | 404 => Ok(()),
            _ => Err(r.error()),
        }
    }
}

fn leer_estado(cuerpo: &str) -> Result<Estado> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Respuesta {
        state: String,
        #[serde(default)]
        error_details: Option<Detalle>,
    }
    #[derive(Deserialize)]
    struct Detalle {
        #[serde(default)]
        code: Option<serde_json::Value>,
        #[serde(default)]
        message: Option<String>,
    }
    let r: Respuesta = serde_json::from_str(cuerpo).map_err(|e| Error::Formato(e.to_string()))?;
    Ok(match r.state.as_str() {
        "Provisioning" => Estado::Preparando,
        "ReadyToConnect" => Estado::ListaParaConectar,
        "Provisioned" => Estado::Lista,
        "WaitingForResources" => Estado::EnCola,
        "Failed" => {
            let (codigo, mensaje) = r
                .error_details
                .map(|d| (d.code.map(|c| c.to_string()), d.message))
                .unwrap_or_default();
            Estado::Fallo(
                format!(
                    "{} {}",
                    codigo.unwrap_or_default().trim_matches('"'),
                    mensaje.unwrap_or_default()
                )
                .trim()
                .to_owned(),
            )
        }
        otro => Estado::Otro(otro.to_owned()),
    })
}

/// `exchangeResponse` es JSON dentro de un texto.
fn intercambio(cuerpo: &str) -> Result<String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Intercambio {
        exchange_response: String,
    }
    let i: Intercambio = serde_json::from_str(cuerpo).map_err(|e| Error::Formato(e.to_string()))?;
    Ok(i.exchange_response)
}

fn leer_respuesta_sdp(cuerpo: &str) -> Result<String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Sdp {
        #[serde(default)]
        sdp: Option<String>,
        #[serde(default)]
        status: Option<String>,
    }
    let s: Sdp =
        serde_json::from_str(&intercambio(cuerpo)?).map_err(|e| Error::Formato(e.to_string()))?;
    match (s.status.as_deref(), s.sdp) {
        (Some("success") | None, Some(sdp)) if !sdp.is_empty() => Ok(sdp),
        (status, _) => Err(Error::WebRtc(format!(
            "the console refused the offer ({})",
            status.unwrap_or("no SDP")
        ))),
    }
}

fn leer_candidatos(cuerpo: &str) -> Result<Vec<CandidatoIce>> {
    serde_json::from_str(&intercambio(cuerpo)?).map_err(|e| Error::Formato(e.to_string()))
}

/// Los candidatos de la consola como `candidate:…`, más los dos IPv4 que esconde su dirección
/// Teredo (`2001:0:…`): Greenlight los agrega con prioridad 1 en el puerto 9002 y en el de Teredo.
pub fn con_teredo(candidatos: &[CandidatoIce]) -> Vec<String> {
    let mut salida = Vec::new();
    for c in candidatos {
        let Some(sdp) = c.sdp() else { continue };
        if let Some((ip, puerto)) = sdp.split_whitespace().nth(4).and_then(teredo) {
            salida.push(format!("candidate:10 1 UDP 1 {ip} 9002 typ host"));
            salida.push(format!("candidate:11 1 UDP 1 {ip} {puerto} typ host"));
        }
        salida.push(sdp.trim().to_owned());
    }
    salida
}

/// IPv4 y puerto públicos de una dirección Teredo (RFC 4380: los dos van invertidos bit a bit).
pub fn teredo(direccion: &str) -> Option<(Ipv4Addr, u16)> {
    let ip: std::net::Ipv6Addr = direccion.parse().ok()?;
    let s = ip.segments();
    if s[0] != 0x2001 || s[1] != 0 {
        return None;
    }
    let [a, b] = (!s[6]).to_be_bytes();
    let [c, d] = (!s[7]).to_be_bytes();
    Some((Ipv4Addr::new(a, b, c, d), !s[5]))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn lee_los_estados() {
        assert_eq!(
            leer_estado(r#"{"state":"Provisioning"}"#).unwrap(),
            Estado::Preparando
        );
        assert_eq!(
            leer_estado(r#"{"state":"ReadyToConnect","errorDetails":null}"#).unwrap(),
            Estado::ListaParaConectar
        );
        assert_eq!(
            leer_estado(r#"{"state":"Provisioned"}"#).unwrap(),
            Estado::Lista
        );
        assert_eq!(
            leer_estado(r#"{"state":"Failed","errorDetails":{"code":"NoPlayableConsole","message":"Console is off"}}"#)
                .unwrap(),
            Estado::Fallo("NoPlayableConsole Console is off".into())
        );
        assert!(leer_estado("{}").is_err());
    }

    #[test]
    fn lee_la_respuesta_sdp() {
        let cuerpo = r#"{"exchangeResponse":"{\"chat\":1,\"sdp\":\"v=0\\r\\no=- 1 2 IN IP4 127.0.0.1\\r\\n\",\"sdpType\":\"answer\",\"status\":\"success\"}","errorDetails":null}"#;
        assert!(leer_respuesta_sdp(cuerpo).unwrap().starts_with("v=0\r\n"));
        let rechazo = r#"{"exchangeResponse":"{\"status\":\"failed\"}"}"#;
        assert!(matches!(leer_respuesta_sdp(rechazo), Err(Error::WebRtc(_))));
    }

    #[test]
    fn lee_los_candidatos_de_la_consola() {
        let cuerpo = r#"{"exchangeResponse":"[{\"candidate\":\"a=candidate:1 1 UDP 100 192.168.1.20 9002 typ host \",\"messageType\":\"iceCandidate\",\"sdpMLineIndex\":\"0\",\"sdpMid\":\"0\"},{\"candidate\":\"a=candidate:2 1 UDP 1 2001:0:338c:24f4:3c6b:3a63:3f57:fef7 9002 typ host \",\"messageType\":\"iceCandidate\",\"sdpMLineIndex\":\"0\",\"sdpMid\":\"0\"},{\"candidate\":\"a=end-of-candidates\",\"messageType\":\"iceCandidate\",\"sdpMLineIndex\":\"0\",\"sdpMid\":\"0\"}]"}"#;
        let c = con_teredo(&leer_candidatos(cuerpo).unwrap());
        assert_eq!(
            c,
            [
                "candidate:1 1 UDP 100 192.168.1.20 9002 typ host",
                "candidate:10 1 UDP 1 192.168.1.8 9002 typ host",
                "candidate:11 1 UDP 1 192.168.1.8 50588 typ host",
                "candidate:2 1 UDP 1 2001:0:338c:24f4:3c6b:3a63:3f57:fef7 9002 typ host",
            ]
        );
    }

    #[test]
    fn teredo_como_el_rfc() {
        // RFC 4380 §4: 2001:0:4136:e378:8000:63bf:3fff:fdd2 → 192.0.2.45:40000.
        assert_eq!(
            teredo("2001:0:4136:e378:8000:63bf:3fff:fdd2"),
            Some((Ipv4Addr::new(192, 0, 2, 45), 40000))
        );
        assert_eq!(teredo("2001:db8::1"), None);
        assert_eq!(teredo("192.168.1.2"), None);
    }

    #[test]
    fn candidato_propio_en_json() {
        let c =
            CandidatoIce::propio("candidate:1 1 udp 2130706431 192.168.1.5 50000 typ host".into());
        let v = serde_json::to_value([c]).unwrap();
        assert_eq!(v[0]["sdpMLineIndex"], "0");
        assert_eq!(v[0]["sdpMid"], "0");
        assert!(
            v[0]["candidate"]
                .as_str()
                .unwrap()
                .starts_with("candidate:")
        );
    }
}
