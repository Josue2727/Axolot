//! Encender y apagar la consola por internet, como la app de Xbox: `POST /commands` de
//! `xccs.xboxlive.com` con `Power`/`WakeUp` o `Power`/`TurnOff`, y `GET /opStatus` para saber
//! si la consola recibió la orden. Sale de `xbox-webapi-node` (`src/provider/smartglass.ts`,
//! el que usa Greenlight) y de `xbox-webapi-python` (`provider/smartglass`), los dos MIT.
//!
//! Pide el XSTS de `http://xboxlive.com` ([`crate::cuenta::RP_XBOXLIVE`]) en la cabecera
//! `XBL3.0 x=<uhs>;<token>` y que la consola tenga activadas las «Funciones remotas». Solo
//! despierta una consola en modo de energía «Suspensión»: en «Ahorro de energía» no escucha.
//! El id de la consola es el mismo `serverId` de Remote Play (Greenlight abre el stream con el
//! `id` de la lista de `xccs`).

use std::fmt;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::json;

use crate::api::{self, Encendido};
use crate::cuenta::{self, RP_GSSV, RP_XBOXLIVE, TokenStream, TokenUsuario, Xsts};
use crate::http::{self, Respuesta};
use crate::{Error, Esperando, Result, id_nuevo};

const URL_XCCS: &str = "https://xccs.xboxlive.com";
/// Lo que puede tardar en encenderse y aparecer encendida en Remote Play.
const ESPERA_ENCENDIDO: Duration = Duration::from_secs(90);
/// Cada cuánto preguntar si ya se encendió.
const SONDEO: Duration = Duration::from_secs(3);
/// Una consola en «Suspensión» sigue conectada a Xbox Live y suele recibir la orden en
/// segundos. Si la lista la sigue dando en reposo y en este tiempo no la recibió, está apagada
/// del todo: el servidor guarda el último estado (pasa con «Ahorro de energía», al apagarla
/// manteniendo el botón o al desenchufarla). Una Xbox One S tras unas 2,5 h en suspensión
/// tardó entre 30 y 47 s en recibirla, así que el corte deja margen.
const ENTREGA_EN_REPOSO: Duration = Duration::from_secs(60);
/// Lo que puede tardar en dormirse después de `TurnOff`: una Xbox One S tardó 60–80 s.
const ESPERA_REPOSO: Duration = Duration::from_secs(90);
/// Cada cuánto preguntar si ya se durmió.
const SONDEO_REPOSO: Duration = Duration::from_secs(5);

/// Autorización para `xccs` (`XBL3.0 x=<uhs>;<token>`). `Debug` no la muestra.
#[derive(Clone)]
pub struct TokenWeb {
    autorizacion: String,
}

impl fmt::Debug for TokenWeb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TokenWeb").finish_non_exhaustive()
    }
}

impl TokenWeb {
    /// Del XSTS de [`crate::cuenta::RP_XBOXLIVE`] (el que trae el gamertag).
    pub fn de(xsts: &Xsts) -> Result<Self> {
        let uhs = xsts
            .uhs()
            .ok_or_else(|| Error::Formato("XSTS without user hash".into()))?;
        Ok(TokenWeb {
            autorizacion: format!("XBL3.0 x={uhs};{}", xsts.token),
        })
    }

    /// Con el token de Microsoft ya refrescado ([`cuenta::refrescar`]).
    pub fn de_usuario(usuario: &TokenUsuario) -> Result<Self> {
        let xbl = cuenta::token_xbl(&usuario.access_token)?;
        TokenWeb::de(&cuenta::xsts(&xbl, RP_XBOXLIVE)?)
    }
}

/// Los dos tokens de [`encender`] (el de `xccs` y el de Remote Play) con un solo token de Xbox
/// Live.
pub fn tokens_para_encender(usuario: &TokenUsuario) -> Result<(TokenWeb, TokenStream)> {
    let xbl = cuenta::token_xbl(&usuario.access_token)?;
    let web = TokenWeb::de(&cuenta::xsts(&xbl, RP_XBOXLIVE)?)?;
    let stream = cuenta::token_stream(&cuenta::xsts(&xbl, RP_GSSV)?)?;
    Ok((web, stream))
}

/// Las órdenes de energía.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orden {
    /// `WakeUp`: enciende una consola en suspensión.
    Encender,
    /// `TurnOff`: la apaga (con «Suspensión», queda en suspensión).
    Apagar,
}

impl Orden {
    fn comando(self) -> &'static str {
        match self {
            Orden::Encender => "WakeUp",
            Orden::Apagar => "TurnOff",
        }
    }

    fn que(self) -> &'static str {
        match self {
            Orden::Encender => "power on",
            Orden::Apagar => "power off",
        }
    }
}

/// Lo que contestó `xccs` al recibir una orden.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recibida {
    /// Para preguntar después por el resultado ([`estado`]).
    pub op_id: String,
    /// Cómo veía el servidor la consola al recibir la orden.
    pub estado: Option<Encendido>,
}

/// Cómo va una orden (`GET /opStatus`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EstadoOrden {
    /// `Pending` o `Paused`: la consola todavía no la recibió.
    Pendiente,
    /// `Succeeded`.
    Hecha,
    /// `Error`, `TimedOut`, `OffConsoleError`…, con el código más preciso que haya.
    Fallo(String),
}

/// Manda una orden de energía a la consola `consola` (su `serverId`).
pub fn enviar(token: &TokenWeb, consola: &str, orden: Orden) -> Result<Recibida> {
    enviar_en(URL_XCCS, token, consola, orden)
}

/// Pregunta cómo va la orden `op_id`.
pub fn estado(token: &TokenWeb, consola: &str, op_id: &str) -> Result<EstadoOrden> {
    estado_en(URL_XCCS, token, consola, op_id)
}

/// Enciende la consola y espera a que Remote Play la vea encendida (hasta 90 s). Corta antes
/// si `xccs` dice que la consola no recibió la orden. `stream` es para ver la lista de
/// Remote Play ([`api::consolas`]).
pub fn encender(
    token: &TokenWeb,
    stream: &TokenStream,
    consola: &str,
    parar: &dyn Fn() -> bool,
) -> Result<()> {
    encender_en(
        URL_XCCS,
        token,
        stream,
        consola,
        (ESPERA_ENCENDIDO, SONDEO, ENTREGA_EN_REPOSO),
        parar,
    )
}

fn cabeceras<'a>(token: &'a TokenWeb, contrato: &'a str) -> [(&'a str, &'a str); 4] {
    [
        ("x-xbl-contract-version", contrato),
        ("skillplatform", "RemoteManagement"),
        ("Accept-Language", "en-US"),
        ("Authorization", token.autorizacion.as_str()),
    ]
}

fn enviar_en(base: &str, token: &TokenWeb, consola: &str, orden: Orden) -> Result<Recibida> {
    let cuerpo = json!({
        "destination": "Xbox",
        "type": "Power",
        "command": orden.comando(),
        "sessionId": id_nuevo(),
        "sourceId": "com.microsoft.smartglass",
        "parameters": [{}],
        "linkedXboxId": consola,
    });
    let url = format!("{base}/commands");
    let r = http::post_json(&url, &cabeceras(token, "4"), &cuerpo, orden.que())?;
    let recibida = leer_recibida(&r)?;
    tracing::info!(
        "xbox: {} accepted by the server (console was {})",
        orden.que(),
        recibida
            .estado
            .as_ref()
            .map_or("unknown", Encendido::nombre)
    );
    Ok(recibida)
}

fn estado_en(base: &str, token: &TokenWeb, consola: &str, op_id: &str) -> Result<EstadoOrden> {
    let [contrato, plataforma, idioma, autorizacion] = cabeceras(token, "3");
    let cabeceras = [
        contrato,
        plataforma,
        idioma,
        autorizacion,
        ("x-xbl-opId", op_id),
        ("x-xbl-deviceId", consola),
    ];
    let r = http::get(
        &format!("{base}/opStatus"),
        &cabeceras,
        "power command status",
    )?;
    if !r.ok() {
        return Err(r.error());
    }
    leer_estado(&r.cuerpo)
}

/// [`encender`] contra otro servidor y con otros tiempos (`plazo`, `cada` y `entrega`, ver
/// [`ENTREGA_EN_REPOSO`]), para las pruebas.
fn encender_en(
    base: &str,
    token: &TokenWeb,
    stream: &TokenStream,
    consola: &str,
    (plazo, cada, entrega): (Duration, Duration, Duration),
    parar: &dyn Fn() -> bool,
) -> Result<()> {
    let inicio = Instant::now();
    let recibida = enviar_en(base, token, consola, Orden::Encender)?;
    let mut pendiente = !recibida.op_id.is_empty();
    let mut entregada = false;
    let mut anterior: Option<Encendido> = None;
    loop {
        if parar() {
            return Err(Error::Cancelado);
        }
        if inicio.elapsed() > plazo {
            tracing::warn!(
                "xbox: the console didn't turn on after {} s (last state {}, command {})",
                plazo.as_secs(),
                anterior.as_ref().map_or("unknown", Encendido::nombre),
                if entregada {
                    "delivered"
                } else {
                    "not confirmed"
                }
            );
            return Err(Error::Espera(Esperando::Encendido));
        }
        if !dormir(cada, parar) {
            return Err(Error::Cancelado);
        }
        if pendiente {
            match estado_en(base, token, consola, &recibida.op_id) {
                Ok(EstadoOrden::Pendiente) => {}
                Ok(EstadoOrden::Hecha) => {
                    tracing::info!(
                        "xbox: the console got the power on command after {} ms",
                        inicio.elapsed().as_millis()
                    );
                    pendiente = false;
                    entregada = true;
                }
                Ok(EstadoOrden::Fallo(codigo)) => {
                    tracing::warn!("xbox: power on failed on the console side: {codigo}");
                    return Err(Error::Energia(codigo));
                }
                // No es grave: la lista de Remote Play dice igual cuándo está encendida.
                Err(e) => {
                    tracing::warn!("xbox: power command status unavailable: {e}");
                    pendiente = false;
                }
            }
        }
        match api::consolas(stream) {
            Ok(lista) => {
                let estado = lista
                    .into_iter()
                    .find(|c| c.id == consola)
                    .map(|c| c.estado);
                if estado != anterior {
                    tracing::info!(
                        "xbox: console state {} after {} ms",
                        estado.as_ref().map_or("not listed", Encendido::nombre),
                        inicio.elapsed().as_millis()
                    );
                }
                // En suspensión también sirve si ya recibió la orden: la sesión termina de
                // despertarla. Si no se puede saber cómo va la orden, también: la sesión la
                // despierta igual (como antes de mandar la orden en reposo).
                match estado {
                    Some(Encendido::Encendida) => return Ok(()),
                    Some(Encendido::Reposo) if entregada || !pendiente => return Ok(()),
                    // En reposo según la lista, pero la orden sigue sin llegar: apagada del
                    // todo (solo si se sabe cómo va la orden).
                    Some(Encendido::Reposo) if pendiente && inicio.elapsed() > entrega => {
                        tracing::warn!(
                            "xbox: the console is listed in standby but didn't get the power on \
                             command in {} s: it looks fully off (stale state on the server)",
                            entrega.as_secs()
                        );
                        return Err(Error::Espera(Esperando::Encendido));
                    }
                    _ => {}
                }
                anterior = estado;
            }
            Err(Error::Vencido) => return Err(Error::Vencido),
            Err(e) => tracing::warn!("xbox: console list while turning on failed: {e}"),
        }
    }
}

/// Después de [`Orden::Apagar`]: espera a que la lista de Remote Play la dé en suspensión o
/// apagada (hasta 90 s). `Ok(false)` si sigue encendida: una Xbox One S aceptó la orden
/// («Succeeded») y casi nunca se durmió (1 de 8 veces; sobre todo después de un stream).
pub fn esperar_reposo(
    stream: &TokenStream,
    consola: &str,
    parar: &dyn Fn() -> bool,
) -> Result<bool> {
    esperar_reposo_con(stream, consola, (ESPERA_REPOSO, SONDEO_REPOSO), parar)
}

fn esperar_reposo_con(
    stream: &TokenStream,
    consola: &str,
    (plazo, cada): (Duration, Duration),
    parar: &dyn Fn() -> bool,
) -> Result<bool> {
    let inicio = Instant::now();
    let mut anterior: Option<Encendido> = None;
    loop {
        if !dormir(cada, parar) {
            return Err(Error::Cancelado);
        }
        match api::consolas(stream) {
            Ok(lista) => {
                let estado = lista
                    .into_iter()
                    .find(|c| c.id == consola)
                    .map(|c| c.estado);
                if estado != anterior {
                    tracing::info!(
                        "xbox: console state {} after {} ms (waiting for it to sleep)",
                        estado.as_ref().map_or("not listed", Encendido::nombre),
                        inicio.elapsed().as_millis()
                    );
                    anterior = estado.clone();
                }
                if matches!(estado, Some(Encendido::Reposo | Encendido::Apagada)) {
                    return Ok(true);
                }
            }
            Err(Error::Vencido) => return Err(Error::Vencido),
            Err(e) => tracing::warn!("xbox: console list while turning off failed: {e}"),
        }
        if inicio.elapsed() >= plazo {
            tracing::warn!(
                "xbox: the console is still {} {} s after the sleep command: it ignored it",
                anterior.as_ref().map_or("not listed", Encendido::nombre),
                plazo.as_secs()
            );
            return Ok(false);
        }
    }
}

/// Espera `tiempo` de a poco; `false` si piden parar mientras tanto.
fn dormir(tiempo: Duration, parar: &dyn Fn() -> bool) -> bool {
    let fin = Instant::now() + tiempo;
    loop {
        if parar() {
            return false;
        }
        let falta = fin.saturating_duration_since(Instant::now());
        if falta.is_zero() {
            return true;
        }
        std::thread::sleep(falta.min(Duration::from_millis(100)));
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EstadoXccs {
    error_code: String,
}

fn leer_recibida(r: &Respuesta) -> Result<Recibida> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Comando {
        status: EstadoXccs,
        #[serde(default)]
        op_id: Option<String>,
        #[serde(default)]
        destination: Option<Destino>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Destino {
        #[serde(default)]
        power_state: String,
    }
    let comando: Comando = match serde_json::from_str(&r.cuerpo) {
        Ok(c) => c,
        Err(_) if !r.ok() => return Err(r.error()),
        Err(e) => return Err(Error::Formato(e.to_string())),
    };
    if comando.status.error_code != "OK" {
        return Err(Error::Energia(comando.status.error_code));
    }
    if !r.ok() {
        return Err(r.error());
    }
    Ok(Recibida {
        op_id: comando.op_id.unwrap_or_default(),
        estado: comando.destination.map(|d| Encendido::de(&d.power_state)),
    })
}

fn leer_estado(cuerpo: &str) -> Result<EstadoOrden> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Lista {
        #[serde(default)]
        op_status_list: Vec<Nodo>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Nodo {
        operation_status: String,
        #[serde(default)]
        xccs_error_code: Option<String>,
    }
    let lista: Lista = serde_json::from_str(cuerpo).map_err(|e| Error::Formato(e.to_string()))?;
    let nodo = lista
        .op_status_list
        .into_iter()
        .next()
        .ok_or_else(|| Error::Formato("empty opStatusList".into()))?;
    Ok(match nodo.operation_status.as_str() {
        "Pending" | "Paused" => EstadoOrden::Pendiente,
        "Succeeded" => EstadoOrden::Hecha,
        otro => EstadoOrden::Fallo(
            nodo.xccs_error_code
                .filter(|c| !c.is_empty())
                .unwrap_or_else(|| otro.to_owned()),
        ),
    })
}

#[cfg(test)]
mod pruebas {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::falso::{Pedido, Servidor};

    fn token() -> TokenWeb {
        TokenWeb {
            autorizacion: "XBL3.0 x=123;token-de-prueba".into(),
        }
    }

    /// Respuesta de `/commands` como la de `xbox-webapi-python` (ids inventados).
    fn recibida(estado: &str) -> String {
        format!(
            r#"{{"status":{{"errorCode":"OK","errorMessage":null}},"result":null,"uiText":null,
            "destination":{{"id":"F4000000000000A1","name":"Sala","locale":"es-MX",
            "powerState":"{estado}","remoteManagementEnabled":"True",
            "consoleStreamingEnabled":"True","consoleType":"XboxOne","wirelessWarning":"",
            "outOfHomeWarning":""}},"userInfo":null,"opId":"op-de-prueba"}}"#
        )
    }

    fn op_status(estado: &str, codigo: &str) -> String {
        format!(
            r#"{{"status":{{"errorCode":"OK","errorMessage":null}},"opStatusList":[
            {{"operationStatus":"{estado}","opId":"op-de-prueba","originatingSessionId":"s",
            "command":"WakeUp","succeeded":false,"consoleStatusCode":null,
            "xccsErrorCode":{codigo},"hResult":null,"message":null}}]}}"#
        )
    }

    fn lista(estado: &str) -> String {
        format!(
            r#"{{"totalItems":1,"results":[{{"deviceName":"Sala","serverId":"F4000000000000A1",
            "powerState":"{estado}","consoleType":"XboxOne","wirelessWarning":true}}]}}"#
        )
    }

    fn stream(servidor: &Servidor) -> TokenStream {
        TokenStream {
            gs_token: "gs-de-prueba".into(),
            base_uri: servidor.url.clone(),
            region: "Prueba".into(),
            segundos: 3600,
        }
    }

    const RAPIDO: (Duration, Duration, Duration) = (
        Duration::from_secs(5),
        Duration::from_millis(10),
        Duration::from_secs(5),
    );

    #[test]
    fn la_orden_va_como_la_de_la_app_de_xbox() {
        let servidor = Servidor::nuevo(|_| (200, recibida("ConnectedStandby")));
        let r = enviar_en(&servidor.url, &token(), "F4000000000000A1", Orden::Encender).unwrap();
        assert_eq!(
            r,
            Recibida {
                op_id: "op-de-prueba".into(),
                estado: Some(Encendido::Reposo)
            }
        );
        enviar_en(&servidor.url, &token(), "F4000000000000A1", Orden::Apagar).unwrap();

        let pedidos = servidor.pedidos();
        let p = &pedidos[0];
        assert_eq!((p.metodo.as_str(), p.ruta.as_str()), ("POST", "/commands"));
        assert_eq!(
            p.cabecera("Authorization"),
            Some("XBL3.0 x=123;token-de-prueba")
        );
        assert_eq!(p.cabecera("x-xbl-contract-version"), Some("4"));
        assert_eq!(p.cabecera("skillplatform"), Some("RemoteManagement"));
        let cuerpo = p.json();
        assert_eq!(cuerpo["destination"], "Xbox");
        assert_eq!(cuerpo["type"], "Power");
        assert_eq!(cuerpo["command"], "WakeUp");
        assert_eq!(cuerpo["linkedXboxId"], "F4000000000000A1");
        assert_eq!(cuerpo["sourceId"], "com.microsoft.smartglass");
        assert_eq!(cuerpo["parameters"], json!([{}]));
        assert_eq!(cuerpo["sessionId"].as_str().unwrap().len(), 36);
        assert_eq!(pedidos[1].json()["command"], "TurnOff");
    }

    #[test]
    fn sin_funciones_remotas_se_sabe() {
        let servidor = Servidor::nuevo(|_| {
            (
                200,
                r#"{"status":{"errorCode":"RemoteManagementDisabled","errorMessage":null},"opId":null}"#
                    .into(),
            )
        });
        let e =
            enviar_en(&servidor.url, &token(), "F4000000000000A1", Orden::Encender).unwrap_err();
        assert!(e.funciones_remotas_apagadas(), "{e:?}");
        // Un error HTTP sin cuerpo de xccs queda como HTTP.
        let servidor = Servidor::nuevo(|_| (500, "<html>".into()));
        assert!(matches!(
            enviar_en(&servidor.url, &token(), "F4000000000000A1", Orden::Apagar),
            Err(Error::Http { codigo: 500, .. })
        ));
    }

    #[test]
    fn pregunta_como_va_la_orden() {
        let servidor = Servidor::nuevo(|_| (200, op_status("Succeeded", "null")));
        assert_eq!(
            estado_en(&servidor.url, &token(), "F4000000000000A1", "op-de-prueba").unwrap(),
            EstadoOrden::Hecha
        );
        let p = &servidor.pedidos()[0];
        assert_eq!((p.metodo.as_str(), p.ruta.as_str()), ("GET", "/opStatus"));
        assert_eq!(p.cabecera("x-xbl-contract-version"), Some("3"));
        assert_eq!(p.cabecera("x-xbl-opId"), Some("op-de-prueba"));
        assert_eq!(p.cabecera("x-xbl-deviceId"), Some("F4000000000000A1"));

        assert_eq!(
            leer_estado(&op_status("Pending", "null")).unwrap(),
            EstadoOrden::Pendiente
        );
        assert_eq!(
            leer_estado(&op_status("OffConsoleError", "null")).unwrap(),
            EstadoOrden::Fallo("OffConsoleError".into())
        );
        assert_eq!(
            leer_estado(&op_status("Error", "\"XboxNotPaired\"")).unwrap(),
            EstadoOrden::Fallo("XboxNotPaired".into())
        );
        assert!(leer_estado(r#"{"opStatusList":[]}"#).is_err());
    }

    /// La lista de Remote Play: la consola sale encendida los primeros `vueltas` pedidos y
    /// después `luego`.
    fn durmiendo(vueltas: usize, luego: &'static str) -> (Servidor, Arc<Mutex<usize>>) {
        let listas = Arc::new(Mutex::new(0));
        let contador = Arc::clone(&listas);
        let servidor = Servidor::nuevo(move |p: &Pedido| match p.ruta.as_str() {
            "/v6/servers/home" => {
                let mut n = contador.lock().unwrap();
                *n += 1;
                (200, lista(if *n > vueltas { luego } else { "On" }))
            }
            _ => (404, String::new()),
        });
        (servidor, listas)
    }

    const REPOSO_RAPIDO: (Duration, Duration) =
        (Duration::from_millis(300), Duration::from_millis(10));

    #[test]
    fn sabe_si_la_consola_se_durmio_de_verdad() {
        for luego in ["ConnectedStandby", "Off"] {
            let (servidor, listas) = durmiendo(2, luego);
            let s = stream(&servidor);
            let durmio = esperar_reposo_con(
                &s,
                "F4000000000000A1",
                (Duration::from_secs(5), Duration::ZERO),
                &|| false,
            );
            assert!(durmio.unwrap(), "{luego}");
            assert_eq!(
                *listas.lock().unwrap(),
                3,
                "deja de preguntar en cuanto se duerme"
            );
        }
    }

    #[test]
    fn si_la_consola_ignora_el_reposo_lo_dice_a_tiempo() {
        let (servidor, _) = durmiendo(usize::MAX, "On");
        let s = stream(&servidor);
        let t = Instant::now();
        let durmio = esperar_reposo_con(&s, "F4000000000000A1", REPOSO_RAPIDO, &|| false);
        assert!(!durmio.unwrap());
        assert!(t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
        // Sin la consola en la lista tampoco se da por dormida.
        let (servidor, _) = durmiendo(0, "On");
        let s = stream(&servidor);
        assert!(!esperar_reposo_con(&s, "OTRA", REPOSO_RAPIDO, &|| false).unwrap());
        // Y se puede cortar.
        let e = esperar_reposo_con(&s, "F4000000000000A1", REPOSO_RAPIDO, &|| true).unwrap_err();
        assert!(matches!(e, Error::Cancelado), "{e:?}");
    }

    /// Un servidor que hace de `xccs` y de la lista de Remote Play: la consola aparece
    /// apagada hasta que pasaron `vueltas` pedidos de la lista.
    fn encendiendo(vueltas: usize, op: &'static str) -> (Servidor, Arc<Mutex<usize>>) {
        let listas = Arc::new(Mutex::new(0));
        let contador = Arc::clone(&listas);
        let servidor = Servidor::nuevo(move |p: &Pedido| match p.ruta.as_str() {
            "/commands" => (200, recibida("Off")),
            "/opStatus" => (200, op_status(op, "null")),
            "/v6/servers/home" => {
                let mut n = contador.lock().unwrap();
                *n += 1;
                (200, lista(if *n > vueltas { "On" } else { "Off" }))
            }
            _ => (404, String::new()),
        });
        (servidor, listas)
    }

    #[test]
    fn enciende_y_espera_a_que_este_lista() {
        let (servidor, listas) = encendiendo(3, "Succeeded");
        let s = stream(&servidor);
        encender_en(
            &servidor.url,
            &token(),
            &s,
            "F4000000000000A1",
            RAPIDO,
            &|| false,
        )
        .unwrap();
        assert_eq!(*listas.lock().unwrap(), 4);
        let pedidos = servidor.pedidos();
        assert_eq!(pedidos.iter().filter(|p| p.ruta == "/commands").count(), 1);
        // Después de «Succeeded» ya no pregunta por la orden.
        assert_eq!(pedidos.iter().filter(|p| p.ruta == "/opStatus").count(), 1);
        let lista = pedidos
            .iter()
            .find(|p| p.ruta == "/v6/servers/home")
            .unwrap();
        assert_eq!(lista.cabecera("Authorization"), Some("Bearer gs-de-prueba"));
    }

    #[test]
    fn si_la_consola_no_recibe_la_orden_corta_enseguida() {
        let (servidor, _) = encendiendo(1000, "OffConsoleError");
        let s = stream(&servidor);
        let e = encender_en(
            &servidor.url,
            &token(),
            &s,
            "F4000000000000A1",
            RAPIDO,
            &|| false,
        )
        .unwrap_err();
        assert!(
            matches!(&e, Error::Energia(c) if c == "OffConsoleError"),
            "{e:?}"
        );
    }

    #[test]
    fn si_no_se_enciende_se_rinde_a_tiempo() {
        let (servidor, _) = encendiendo(1000, "Pending");
        let s = stream(&servidor);
        let plazo = (
            Duration::from_millis(200),
            Duration::from_millis(10),
            Duration::from_secs(5),
        );
        let e = encender_en(
            &servidor.url,
            &token(),
            &s,
            "F4000000000000A1",
            plazo,
            &|| false,
        )
        .unwrap_err();
        assert!(matches!(e, Error::Espera(Esperando::Encendido)), "{e:?}");
        let parar = encender_en(
            &servidor.url,
            &token(),
            &s,
            "F4000000000000A1",
            RAPIDO,
            &|| true,
        );
        assert!(matches!(parar, Err(Error::Cancelado)));
    }

    /// La lista da la consola en reposo (`ConnectedStandby`) todo el tiempo y la orden queda
    /// como `op`.
    fn en_reposo(op: &'static str) -> Servidor {
        Servidor::nuevo(move |p: &Pedido| match p.ruta.as_str() {
            "/commands" => (200, recibida("ConnectedStandby")),
            "/opStatus" => (200, op_status(op, "null")),
            "/v6/servers/home" => (200, lista("ConnectedStandby")),
            _ => (404, String::new()),
        })
    }

    #[test]
    fn en_reposo_de_verdad_recibe_la_orden_y_sigue() {
        let servidor = en_reposo("Succeeded");
        let s = stream(&servidor);
        encender_en(
            &servidor.url,
            &token(),
            &s,
            "F4000000000000A1",
            RAPIDO,
            &|| false,
        )
        .unwrap();
    }

    #[test]
    fn en_reposo_sin_saber_como_va_la_orden_sigue_con_la_sesion() {
        // `/opStatus` no contesta: no se puede saber si llegó, así que no se la da por apagada.
        let servidor = Servidor::nuevo(|p: &Pedido| match p.ruta.as_str() {
            "/commands" => (200, recibida("ConnectedStandby")),
            "/v6/servers/home" => (200, lista("ConnectedStandby")),
            _ => (500, String::new()),
        });
        let s = stream(&servidor);
        let tiempos = (
            Duration::from_secs(5),
            Duration::from_millis(10),
            Duration::from_millis(1),
        );
        encender_en(
            &servidor.url,
            &token(),
            &s,
            "F4000000000000A1",
            tiempos,
            &|| false,
        )
        .unwrap();
    }

    #[test]
    fn en_reposo_que_tarda_en_recibir_la_orden_no_se_da_por_apagada() {
        // Lo que pasó con una Xbox One S tras unas 2,5 h en suspensión, con los tiempos reales
        // a escala 1:50: la orden sigue pendiente y la lista la da en reposo hasta los 47 s, y
        // después aparece encendida. El corte de [`ENTREGA_EN_REPOSO`] tiene que esperarla.
        let escala = |d: Duration| d / 50;
        let despierta = escala(Duration::from_secs(47));
        let creado = Instant::now();
        let servidor = Servidor::nuevo(move |p: &Pedido| match p.ruta.as_str() {
            "/commands" => (200, recibida("ConnectedStandby")),
            "/opStatus" => (200, op_status("Pending", "null")),
            "/v6/servers/home" if creado.elapsed() < despierta => (200, lista("ConnectedStandby")),
            "/v6/servers/home" => (200, lista("On")),
            _ => (404, String::new()),
        });
        let s = stream(&servidor);
        let tiempos = (
            escala(ESPERA_ENCENDIDO),
            Duration::from_millis(10),
            escala(ENTREGA_EN_REPOSO),
        );
        encender_en(
            &servidor.url,
            &token(),
            &s,
            "F4000000000000A1",
            tiempos,
            &|| false,
        )
        .unwrap();
        assert!(creado.elapsed() >= despierta);
    }

    #[test]
    fn en_reposo_segun_el_servidor_pero_apagada_corta_pronto() {
        // El servidor la sigue dando en reposo, pero la orden nunca le llega.
        let servidor = en_reposo("Pending");
        let s = stream(&servidor);
        let tiempos = (
            Duration::from_secs(5),
            Duration::from_millis(10),
            Duration::from_millis(100),
        );
        let inicio = Instant::now();
        let e = encender_en(
            &servidor.url,
            &token(),
            &s,
            "F4000000000000A1",
            tiempos,
            &|| false,
        )
        .unwrap_err();
        assert!(matches!(e, Error::Espera(Esperando::Encendido)), "{e:?}");
        assert!(
            inicio.elapsed() < Duration::from_secs(3),
            "{:?}",
            inicio.elapsed()
        );
    }

    #[test]
    fn el_token_web_lleva_el_hash_y_no_se_ve_en_debug() {
        let xsts: Xsts = serde_json::from_str(
            r#"{"Token":"secreto","DisplayClaims":{"xui":[{"uhs":"987","gtg":"Ajolote"}]}}"#,
        )
        .unwrap();
        let t = TokenWeb::de(&xsts).unwrap();
        assert_eq!(t.autorizacion, "XBL3.0 x=987;secreto");
        assert!(!format!("{t:?}").contains("secreto"));
        let sin_uhs: Xsts = serde_json::from_str(r#"{"Token":"t"}"#).unwrap();
        assert!(TokenWeb::de(&sin_uhs).is_err());
    }
}
