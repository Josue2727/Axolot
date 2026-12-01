// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Extra: control local por HTTP para Stream Deck, Bitfocus Companion o scripts: capturas,
//! grabación y clips de la ventana que está mostrando video (el visor de capturadora o el
//! stream de Remote Play).
//!
//! - Solo escucha en `127.0.0.1` y solo mientras hay video; si el puerto está ocupado (por
//!   ejemplo, el otro visor de Axolot lo tiene), lo vuelve a intentar cada
//!   [`REINTENTO`] y lo toma cuando queda libre.
//! - Cada pedido lleva el token de Ajustes: `Authorization: Bearer <token>`,
//!   `X-Axolot-Token: <token>` o `?token=<token>`. Sin él, `401`.
//! - El `Host` tiene que ser `127.0.0.1`, `localhost` o `[::1]` (contra el «DNS rebinding»).
//! - Un pedido por vez, como mucho [`MAX_PEDIDO`] bytes y [`ESPERA`] para llegar entero.
//!
//! | Pedido | Hace |
//! |---|---|
//! | `GET /v1/status` | `{"api":1,"source":…,"recording":…,"screenshots":…,"clips":…}` |
//! | `POST /v1/screenshot` | captura de pantalla |
//! | `POST /v1/record/toggle`, `/start`, `/stop` | grabación de la partida (OBS) |
//! | `POST /v1/clip?seconds=30` | clip de los últimos segundos (sin `seconds`, los de F9) |
//! | `POST /v1/report/start?minutes=5` | informe de rendimiento (1 a 30 min; sin `minutes`, 5) |
//! | `POST /v1/report/stop` | lo para y lo guarda |
//! | `POST /v1/marker` | marca en el informe (como F10) |
//!
//! Las órdenes se encolan y contestan `202`; lo que pase después se ve en los avisos de la
//! ventana, igual que con el teclado.

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Puerto de Ajustes si no se cambia (fuera de los de Sunshine, OBS y los efímeros de Windows).
pub const PUERTO_POR_DEFECTO: u16 = 38_470;
/// Cada cuánto se reintenta tomar el puerto si está ocupado.
pub const REINTENTO: Duration = Duration::from_secs(2);
/// Tamaño máximo de un pedido (línea, cabeceras y cuerpo).
pub const MAX_PEDIDO: usize = 8 * 1024;
/// Tiempo para que llegue el pedido entero y para escribir la respuesta.
pub const ESPERA: Duration = Duration::from_secs(2);
/// Cada cuánto mira el hilo si tiene que parar.
const ATENCION: Duration = Duration::from_millis(100);

/// Qué cambiar de la grabación.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cambio {
    Alternar,
    Empezar,
    Parar,
}

/// Lo que se pide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orden {
    Estado,
    Captura,
    Grabar(Cambio),
    /// Clip de los últimos `n` segundos (`None` = la duración de F9).
    Clip(Option<u32>),
    /// Informe de rendimiento de `n` minutos.
    Informe(u32),
    InformeParar,
    Marca,
}

/// Estado de la ventana que contesta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Estado {
    /// `"capture"`, `"remote_play"` o `"xbox"`.
    pub origen: &'static str,
    /// ¿OBS graba la partida? `None` si no se sabe o no hay OBS.
    pub grabando: Option<bool>,
    /// ¿Se pueden hacer capturas desde aquí?
    pub capturas: bool,
    /// ¿Se pueden guardar clips (OBS con su búfer)?
    pub clips: bool,
    /// ¿Se está midiendo el informe de rendimiento?
    pub midiendo: bool,
}

/// Respuesta del que maneja las órdenes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Respuesta {
    /// Encolada (`202`).
    Hecho,
    /// Para [`Orden::Estado`] (`200`).
    Estado(Estado),
    /// No se puede aquí (`409`), con un código corto en inglés para el script.
    NoDisponible(&'static str),
}

/// Lo que hace falta para escuchar (de Ajustes).
#[derive(Clone, PartialEq, Eq)]
pub struct Config {
    pub puerto: u16,
    pub token: String,
}

impl std::fmt::Debug for Config {
    // El token nunca va a los registros.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("puerto", &self.puerto)
            .field("token", &if self.token.is_empty() { "" } else { "***" })
            .finish()
    }
}

impl Config {
    /// `None` si está apagado o no hay token todavía.
    pub fn de(activo: bool, puerto: i64, token: &str) -> Option<Config> {
        let token = token.trim();
        if !activo || token.len() < 16 {
            return None;
        }
        let puerto = u16::try_from(puerto)
            .ok()
            .filter(|p| *p >= 1024)
            .unwrap_or(PUERTO_POR_DEFECTO);
        Some(Config {
            puerto,
            token: token.to_owned(),
        })
    }
}

/// Un token nuevo: 32 bytes al azar del sistema, en hexadecimal.
pub fn token_nuevo() -> String {
    use rand::RngCore;
    let mut b = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// El servidor en marcha; al soltarlo deja de escuchar.
pub struct Servidor {
    config: Config,
    parar: Arc<AtomicBool>,
    hilo: Option<JoinHandle<()>>,
}

impl Servidor {
    /// Empieza a escuchar en `127.0.0.1:<puerto>` en un hilo propio.
    pub fn iniciar(
        config: Config,
        manejar: impl Fn(Orden) -> Respuesta + Send + 'static,
    ) -> std::io::Result<Servidor> {
        let parar = Arc::new(AtomicBool::new(false));
        let hilo = {
            let parar = Arc::clone(&parar);
            let config = config.clone();
            std::thread::Builder::new()
                .name("axolot-control".into())
                .spawn(move || escuchar(&config, &parar, &manejar))?
        };
        Ok(Servidor {
            config,
            parar,
            hilo: Some(hilo),
        })
    }

    pub fn config(&self) -> &Config {
        &self.config
    }
}

impl Drop for Servidor {
    fn drop(&mut self) {
        self.parar.store(true, Ordering::Relaxed);
        if let Some(h) = self.hilo.take() {
            let _ = h.join();
        }
    }
}

fn escuchar(config: &Config, parar: &AtomicBool, manejar: &dyn Fn(Orden) -> Respuesta) {
    let dir = SocketAddr::from((Ipv4Addr::LOCALHOST, config.puerto));
    let mut aviso_ocupado = false;
    while !parar.load(Ordering::Relaxed) {
        let escucha = match TcpListener::bind(dir).and_then(|l| {
            l.set_nonblocking(true)?;
            Ok(l)
        }) {
            Ok(l) => l,
            Err(e) => {
                if !aviso_ocupado {
                    tracing::info!(
                        "control: port {} not available yet ({e}); retrying every {}s",
                        config.puerto,
                        REINTENTO.as_secs()
                    );
                    aviso_ocupado = true;
                }
                dormir_hasta(parar, REINTENTO);
                continue;
            }
        };
        tracing::info!("control: listening on {dir}");
        while !parar.load(Ordering::Relaxed) {
            match escucha.accept() {
                Ok((s, _)) => atender(s, config, manejar),
                Err(e) if e.kind() == ErrorKind::WouldBlock => std::thread::sleep(ATENCION),
                Err(e) => {
                    tracing::warn!("control: accept failed: {e}");
                    std::thread::sleep(ATENCION);
                }
            }
        }
    }
    tracing::info!("control: stopped");
}

fn dormir_hasta(parar: &AtomicBool, cuanto: Duration) {
    let hasta = Instant::now() + cuanto;
    while !parar.load(Ordering::Relaxed) && Instant::now() < hasta {
        std::thread::sleep(ATENCION);
    }
}

fn atender(mut s: TcpStream, config: &Config, manejar: &dyn Fn(Orden) -> Respuesta) {
    // El socket aceptado hereda el modo sin bloqueo en Windows: se vuelve a bloqueante con
    // tiempos de espera.
    let _ = s.set_nonblocking(false);
    let _ = s.set_read_timeout(Some(ESPERA));
    let _ = s.set_write_timeout(Some(ESPERA));
    let (codigo, cuerpo, extra) = match leer_pedido(&mut s) {
        Ok(p) => responder(&p, config, manejar),
        Err(Malo::Grande) => (413, error("too_large"), ""),
        Err(Malo::Formato) => (400, error("bad_request"), ""),
        Err(Malo::Corto) => return,
    };
    let texto = match codigo {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Content Too Large",
        _ => "Error",
    };
    let r = format!(
        "HTTP/1.1 {codigo} {texto}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n{extra}\r\n{cuerpo}",
        cuerpo.len()
    );
    let _ = s.write_all(r.as_bytes());
    let _ = s.flush();
}

/// Un pedido ya leído.
#[derive(Debug, Default, PartialEq, Eq)]
struct Pedido {
    metodo: String,
    ruta: String,
    consulta: String,
    host: Option<String>,
    token: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
enum Malo {
    Grande,
    Formato,
    /// Se cortó o no llegó a tiempo: no se contesta.
    Corto,
}

fn leer_pedido(s: &mut impl Read) -> Result<Pedido, Malo> {
    let mut buf = Vec::with_capacity(1024);
    let mut trozo = [0u8; 1024];
    let fin_cabecera = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        if buf.len() >= MAX_PEDIDO {
            return Err(Malo::Grande);
        }
        match s.read(&mut trozo) {
            Ok(0) | Err(_) => return Err(Malo::Corto),
            Ok(n) => buf.extend_from_slice(&trozo[..n]),
        }
    };
    let cabecera = std::str::from_utf8(&buf[..fin_cabecera]).map_err(|_| Malo::Formato)?;
    let mut lineas = cabecera.split("\r\n");
    let primera = lineas.next().ok_or(Malo::Formato)?;
    let mut partes = primera.split(' ');
    let (Some(metodo), Some(destino), Some(version), None) =
        (partes.next(), partes.next(), partes.next(), partes.next())
    else {
        return Err(Malo::Formato);
    };
    if !version.starts_with("HTTP/1.") || !destino.starts_with('/') {
        return Err(Malo::Formato);
    }
    let (ruta, consulta) = destino.split_once('?').unwrap_or((destino, ""));
    let mut p = Pedido {
        metodo: metodo.to_owned(),
        ruta: ruta.to_owned(),
        consulta: consulta.to_owned(),
        ..Pedido::default()
    };
    let mut largo = 0usize;
    for l in lineas.filter(|l| !l.is_empty()) {
        let (nombre, valor) = l.split_once(':').ok_or(Malo::Formato)?;
        let valor = valor.trim();
        match nombre.trim().to_ascii_lowercase().as_str() {
            "host" => p.host = Some(valor.to_owned()),
            "authorization" => {
                if let Some((esquema, t)) = valor.split_once(' ') {
                    if esquema.eq_ignore_ascii_case("bearer") {
                        p.token = Some(t.trim().to_owned());
                    }
                }
            }
            "x-axolot-token" => p.token = Some(valor.to_owned()),
            "content-length" => largo = valor.parse().map_err(|_| Malo::Formato)?,
            "transfer-encoding" => return Err(Malo::Formato),
            _ => {}
        }
    }
    // El cuerpo no se usa, pero se lee: cerrar con datos sin leer corta la respuesta (RST).
    if fin_cabecera + largo > MAX_PEDIDO {
        return Err(Malo::Grande);
    }
    while buf.len() < fin_cabecera + largo {
        match s.read(&mut trozo) {
            Ok(0) | Err(_) => return Err(Malo::Corto),
            Ok(n) => buf.extend_from_slice(&trozo[..n]),
        }
    }
    Ok(p)
}

/// Valor de `clave` en la consulta (`a=1&b=2`), sin decodificar (no hace falta: hex y números).
fn parametro<'a>(consulta: &'a str, clave: &str) -> Option<&'a str> {
    consulta
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| *k == clave)
        .map(|(_, v)| v)
}

/// Comparación que tarda lo mismo acierte o no.
fn iguales(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

fn host_local(host: &str, puerto: u16) -> bool {
    let (nombre, p) = match host.rsplit_once(':') {
        // `[::1]` sin puerto también tiene «:»; solo cuenta lo de después del corchete.
        Some((n, p)) if !p.ends_with(']') => (n, Some(p)),
        _ => (host, None),
    };
    let nombre_ok = nombre.eq_ignore_ascii_case("localhost")
        || nombre == "127.0.0.1"
        || nombre == "[::1]";
    nombre_ok && p.is_none_or(|p| p.parse() == Ok(puerto))
}

fn error(codigo: &str) -> String {
    format!("{{\"ok\":false,\"error\":\"{codigo}\"}}")
}

fn bool_json(v: Option<bool>) -> &'static str {
    match v {
        Some(true) => "true",
        Some(false) => "false",
        None => "null",
    }
}

fn responder(
    p: &Pedido,
    config: &Config,
    manejar: &dyn Fn(Orden) -> Respuesta,
) -> (u16, String, &'static str) {
    if !p.host.as_deref().is_some_and(|h| host_local(h, config.puerto)) {
        return (403, error("bad_host"), "");
    }
    let token = p
        .token
        .as_deref()
        .or_else(|| parametro(&p.consulta, "token"))
        .unwrap_or("");
    if !iguales(token.as_bytes(), config.token.as_bytes()) {
        return (401, error("unauthorized"), "WWW-Authenticate: Bearer\r\n");
    }
    let (metodo, orden) = match p.ruta.trim_end_matches('/') {
        "/v1/status" => ("GET", Orden::Estado),
        "/v1/screenshot" => ("POST", Orden::Captura),
        "/v1/record/toggle" => ("POST", Orden::Grabar(Cambio::Alternar)),
        "/v1/record/start" => ("POST", Orden::Grabar(Cambio::Empezar)),
        "/v1/record/stop" => ("POST", Orden::Grabar(Cambio::Parar)),
        "/v1/clip" => {
            let segundos = match parametro(&p.consulta, "seconds") {
                None => None,
                Some(s) => match s.parse::<u32>() {
                    Ok(n) if n >= 1 => Some(n),
                    _ => return (400, error("bad_seconds"), ""),
                },
            };
            ("POST", Orden::Clip(segundos))
        }
        "/v1/report/start" => {
            let minutos = match parametro(&p.consulta, "minutes") {
                None => 5,
                Some(s) => match s.parse::<u32>() {
                    Ok(n) if (1..=30).contains(&n) => n,
                    _ => return (400, error("bad_minutes"), ""),
                },
            };
            ("POST", Orden::Informe(minutos))
        }
        "/v1/report/stop" => ("POST", Orden::InformeParar),
        "/v1/marker" => ("POST", Orden::Marca),
        _ => return (404, error("not_found"), ""),
    };
    if p.metodo != metodo {
        let permitido = if metodo == "GET" {
            "Allow: GET\r\n"
        } else {
            "Allow: POST\r\n"
        };
        return (405, error("method_not_allowed"), permitido);
    }
    tracing::info!("control: {orden:?}");
    match manejar(orden) {
        Respuesta::Hecho => (202, "{\"ok\":true}".to_owned(), ""),
        Respuesta::Estado(e) => (
            200,
            format!(
                "{{\"ok\":true,\"api\":1,\"source\":\"{}\",\"recording\":{},\"screenshots\":{},\
                 \"clips\":{},\"measuring\":{}}}",
                e.origen,
                bool_json(e.grabando),
                e.capturas,
                e.clips,
                e.midiendo
            ),
            "",
        ),
        Respuesta::NoDisponible(c) => (409, error(c), ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    fn config(puerto: u16) -> Config {
        Config {
            puerto,
            token: TOKEN.into(),
        }
    }

    fn pedido(texto: &str) -> Result<Pedido, Malo> {
        leer_pedido(&mut std::io::Cursor::new(texto.as_bytes().to_vec()))
    }

    fn contestar(texto: &str) -> (u16, String) {
        let p = pedido(texto).unwrap();
        let (c, b, _) = responder(&p, &config(38_470), &|o| match o {
            Orden::Estado => Respuesta::Estado(Estado {
                origen: "capture",
                grabando: Some(false),
                capturas: true,
                clips: true,
                midiendo: false,
            }),
            Orden::Captura => Respuesta::NoDisponible("screenshots_unavailable"),
            _ => Respuesta::Hecho,
        });
        (c, b)
    }

    #[test]
    fn lee_pedidos() {
        let p = pedido(
            "POST /v1/clip?seconds=30 HTTP/1.1\r\nHost: 127.0.0.1:38470\r\n\
             Authorization: Bearer abc\r\nContent-Length: 2\r\n\r\n{}",
        )
        .unwrap();
        assert_eq!(p.metodo, "POST");
        assert_eq!(p.ruta, "/v1/clip");
        assert_eq!(parametro(&p.consulta, "seconds"), Some("30"));
        assert_eq!(p.token.as_deref(), Some("abc"));
        assert_eq!(pedido("GET /x HTTP/1.1\r\nHost: a\r\n"), Err(Malo::Corto));
        assert_eq!(pedido("GET x HTTP/1.1\r\n\r\n"), Err(Malo::Formato));
        assert_eq!(pedido("HOLA\r\n\r\n"), Err(Malo::Formato));
        let grande = format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "a".repeat(MAX_PEDIDO));
        assert_eq!(pedido(&grande), Err(Malo::Grande));
        assert_eq!(
            pedido("POST / HTTP/1.1\r\nContent-Length: 99999\r\n\r\n"),
            Err(Malo::Grande)
        );
        assert_eq!(
            pedido("POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n"),
            Err(Malo::Formato)
        );
    }

    #[test]
    fn host_y_token() {
        assert!(host_local("127.0.0.1:38470", 38_470));
        assert!(host_local("localhost", 38_470));
        assert!(host_local("LOCALHOST:38470", 38_470));
        assert!(host_local("[::1]:38470", 38_470));
        assert!(host_local("[::1]", 38_470));
        assert!(!host_local("127.0.0.1:80", 38_470));
        assert!(!host_local("malo.example:38470", 38_470));
        assert!(!host_local("127.0.0.1.malo.example", 38_470));
        let h = "Host: localhost:38470\r\n";
        assert_eq!(contestar(&format!("GET /v1/status HTTP/1.1\r\n{h}\r\n")).0, 401);
        assert_eq!(
            contestar(&format!("GET /v1/status?token=mal HTTP/1.1\r\n{h}\r\n")).0,
            401
        );
        let bien = contestar(&format!("GET /v1/status?token={TOKEN} HTTP/1.1\r\n{h}\r\n"));
        assert_eq!(bien.0, 200);
        assert_eq!(
            bien.1,
            "{\"ok\":true,\"api\":1,\"source\":\"capture\",\"recording\":false,\
             \"screenshots\":true,\"clips\":true,\"measuring\":false}"
        );
        assert_eq!(
            contestar(&format!(
                "GET /v1/status HTTP/1.1\r\nHost: otro:38470\r\nX-Axolot-Token: {TOKEN}\r\n\r\n"
            ))
            .0,
            403
        );
        assert_eq!(
            contestar(&format!(
                "GET /v1/status HTTP/1.1\r\n{h}X-Axolot-Token: {TOKEN}\r\n\r\n"
            ))
            .0,
            200
        );
        assert!(iguales(b"abc", b"abc"));
        assert!(!iguales(b"abc", b"abd"));
        assert!(!iguales(b"abc", b"abcd"));
    }

    #[test]
    fn rutas() {
        let h = format!("Host: 127.0.0.1\r\nAuthorization: Bearer {TOKEN}\r\n");
        let ir = |linea: &str| contestar(&format!("{linea} HTTP/1.1\r\n{h}\r\n"));
        assert_eq!(ir("POST /v1/record/toggle").0, 202);
        assert_eq!(ir("POST /v1/clip?seconds=45").0, 202);
        assert_eq!(ir("POST /v1/clip").0, 202);
        assert_eq!(ir("POST /v1/clip?seconds=0").0, 400);
        assert_eq!(ir("POST /v1/clip?seconds=x").0, 400);
        assert_eq!(ir("GET /v1/clip").0, 405);
        assert_eq!(ir("POST /v1/status").0, 405);
        assert_eq!(ir("POST /v1/nada").0, 404);
        assert_eq!(ir("POST /v1/report/start?minutes=10").0, 202);
        assert_eq!(ir("POST /v1/report/start").0, 202);
        assert_eq!(ir("POST /v1/report/start?minutes=31").0, 400);
        assert_eq!(ir("POST /v1/report/stop").0, 202);
        assert_eq!(ir("POST /v1/marker").0, 202);
        assert_eq!(ir("GET /v1/marker").0, 405);
        assert_eq!(
            ir("POST /v1/screenshot"),
            (409, "{\"ok\":false,\"error\":\"screenshots_unavailable\"}".to_owned())
        );
    }

    #[test]
    fn config_de_ajustes() {
        assert_eq!(Config::de(false, 38_470, TOKEN), None);
        assert_eq!(Config::de(true, 38_470, "corto"), None);
        assert_eq!(Config::de(true, 80, TOKEN).unwrap().puerto, PUERTO_POR_DEFECTO);
        assert_eq!(Config::de(true, 70_000, TOKEN).unwrap().puerto, PUERTO_POR_DEFECTO);
        assert_eq!(Config::de(true, 40_000, TOKEN).unwrap().puerto, 40_000);
        assert!(!format!("{:?}", config(1)).contains(TOKEN));
        let t = token_nuevo();
        assert_eq!(t.len(), 64);
        assert_ne!(t, token_nuevo());
    }

    /// De punta a punta por TCP en 127.0.0.1, en un puerto libre.
    #[test]
    fn por_tcp() {
        let puerto = {
            let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            l.local_addr().unwrap().port()
        };
        let (tx, rx) = mpsc::channel();
        let servidor = Servidor::iniciar(config(puerto), move |o| {
            let _ = tx.send(o);
            Respuesta::Hecho
        })
        .unwrap();
        let pedir = |texto: String| -> Option<String> {
            let hasta = Instant::now() + Duration::from_secs(5);
            loop {
                if let Ok(mut s) = TcpStream::connect((Ipv4Addr::LOCALHOST, puerto)) {
                    s.write_all(texto.as_bytes()).unwrap();
                    let mut r = String::new();
                    s.read_to_string(&mut r).unwrap();
                    return Some(r);
                }
                if Instant::now() > hasta {
                    return None;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        let r = pedir(format!(
            "POST /v1/clip?seconds=20 HTTP/1.1\r\nHost: 127.0.0.1:{puerto}\r\n\
             Authorization: Bearer {TOKEN}\r\nContent-Length: 0\r\n\r\n"
        ))
        .expect("el servidor no escucha");
        assert!(r.starts_with("HTTP/1.1 202 Accepted\r\n"), "{r}");
        assert!(r.ends_with("\r\n\r\n{\"ok\":true}"), "{r}");
        assert_eq!(rx.try_recv(), Ok(Orden::Clip(Some(20))));
        let r = pedir(format!(
            "POST /v1/screenshot HTTP/1.1\r\nHost: 127.0.0.1:{puerto}\r\n\r\n"
        ))
        .unwrap();
        assert!(r.starts_with("HTTP/1.1 401 "), "{r}");
        assert!(rx.try_recv().is_err());
        drop(servidor);
        assert!(TcpStream::connect((Ipv4Addr::LOCALHOST, puerto)).is_err());
    }
}
