// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Control de OBS por obs-websocket 5 (viene con OBS 28+): cada orden recibe respuesta, así
//! que no depende de que Windows entregue un atajo de teclado simulado (se pierde con una
//! ventana de administrador delante o si justo pulsas otra tecla).
//!
//! Solo se conecta a `127.0.0.1`; la contraseña se lee de la configuración de OBS y nunca se
//! escribe en el log.

use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::Engine as _;
use chiaki_i18n::t;
use serde_json::{json, Value as Json};
use sha2::{Digest, Sha256};
use tungstenite::{Message, WebSocket};

/// Espera máxima de cada respuesta.
const ESPERA: Duration = Duration::from_secs(3);
/// Código de obs-websocket: la salida ya estaba en marcha.
pub const YA_EN_MARCHA: i64 = 500;
/// Código de obs-websocket: la salida no estaba en marcha.
pub const NO_EN_MARCHA: i64 = 501;
/// Código de obs-websocket: OBS aún está cargando (obs-websocket 5.3+).
pub const NO_LISTO: i64 = 207;
/// Código de obs-websocket: no existe (escena, fuente…).
pub const NO_EXISTE: i64 = 600;
/// Código de obs-websocket: ya existe.
pub const YA_EXISTE: i64 = 601;
/// Código de obs-websocket: el recurso no está disponible (p. ej. el búfer de repetición
/// apagado en los ajustes de OBS).
pub const NO_DISPONIBLE: i64 = 604;

/// Ajustes de `plugin_config\obs-websocket\config.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ajustes {
    pub activo: bool,
    pub puerto: u16,
    pub clave: Option<String>,
}

pub fn ruta_config() -> PathBuf {
    crate::obs::carpeta_obs().join(r"plugin_config\obs-websocket\config.json")
}

pub fn ajustes_de(j: &Json) -> Ajustes {
    let clave = j
        .get("server_password")
        .and_then(Json::as_str)
        .filter(|c| !c.is_empty());
    Ajustes {
        activo: j.get("server_enabled").and_then(Json::as_bool) == Some(true),
        puerto: j
            .get("server_port")
            .and_then(Json::as_u64)
            .and_then(|p| u16::try_from(p).ok())
            .unwrap_or(4455),
        clave: (j.get("auth_required").and_then(Json::as_bool) != Some(false))
            .then(|| clave.map(str::to_owned))
            .flatten(),
    }
}

pub fn ajustes() -> Option<Ajustes> {
    let t = std::fs::read_to_string(ruta_config()).ok()?;
    serde_json::from_str::<Json>(&t)
        .ok()
        .map(|j| ajustes_de(&j))
}

/// Deja el servidor encendido y con contraseña (crea una si no hay). OBS lo lee al arrancar
/// y avisa en una ventana si `first_load` sigue en `true`. Devuelve si cambió algo.
pub fn encender_en(j: &mut Json, clave_nueva: &mut dyn FnMut() -> String) -> bool {
    if !j.is_object() {
        *j = json!({});
    }
    let antes = j.clone();
    let tiene_clave = j
        .get("server_password")
        .and_then(Json::as_str)
        .is_some_and(|c| !c.is_empty());
    if !tiene_clave {
        j["server_password"] = clave_nueva().into();
    }
    j["server_enabled"] = true.into();
    j["auth_required"] = true.into();
    j["first_load"] = false.into();
    if j.get("server_port").and_then(Json::as_u64).is_none() {
        j["server_port"] = 4455.into();
    }
    if j.get("alerts_enabled").is_none() {
        j["alerts_enabled"] = false.into();
    }
    *j != antes
}

/// Enciende obs-websocket en la configuración de OBS (solo con OBS cerrado: al salir la
/// reescribe). La primera vez guarda una copia `config.json.antes-de-chiaki`.
pub fn encender() -> Result<bool, String> {
    if crate::obs::corriendo() {
        return Err("OBS is running: obs-websocket will be enabled next time".into());
    }
    let ruta = ruta_config();
    let previo = std::fs::read_to_string(&ruta).ok();
    let mut j = previo
        .as_deref()
        .and_then(|t| serde_json::from_str::<Json>(t).ok())
        .unwrap_or_else(|| json!({}));
    let mut clave = || {
        let b: [u8; 16] = rand::random();
        b.iter().map(|x| format!("{x:02x}")).collect::<String>()
    };
    if !encender_en(&mut j, &mut clave) {
        return Ok(false);
    }
    if let Some(dir) = ruta.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    if let Some(t) = &previo {
        let copia = ruta.with_extension("json.antes-de-chiaki");
        if !copia.exists() {
            std::fs::write(&copia, t).map_err(|e| format!("{}: {e}", copia.display()))?;
        }
    }
    let texto = serde_json::to_string_pretty(&j).map_err(|e| e.to_string())?;
    std::fs::write(&ruta, texto).map_err(|e| format!("{}: {e}", ruta.display()))?;
    Ok(true)
}

/// Respuesta al reto de obs-websocket 5:
/// `base64(sha256(base64(sha256(clave + sal)) + reto))`.
pub fn autenticacion(clave: &str, sal: &str, reto: &str) -> String {
    let b64 = base64::engine::general_purpose::STANDARD;
    let secreto = b64.encode(Sha256::digest(format!("{clave}{sal}").as_bytes()));
    b64.encode(Sha256::digest(format!("{secreto}{reto}").as_bytes()))
}

/// Error de una petición: código de obs-websocket (si OBS respondió) y texto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fallo {
    pub codigo: Option<i64>,
    pub texto: String,
}

impl Fallo {
    fn red(e: impl std::fmt::Display) -> Fallo {
        Fallo {
            codigo: None,
            texto: format!("obs-websocket: {e}"),
        }
    }
}

impl std::fmt::Display for Fallo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.texto)
    }
}

/// Conexión identificada con OBS.
pub struct Obs {
    ws: WebSocket<TcpStream>,
    siguiente: u64,
}

impl Obs {
    pub fn conectar(puerto: u16, clave: Option<&str>) -> Result<Obs, Fallo> {
        let dir = SocketAddr::from((Ipv4Addr::LOCALHOST, puerto));
        let tcp =
            TcpStream::connect_timeout(&dir, Duration::from_millis(500)).map_err(Fallo::red)?;
        let _ = tcp.set_read_timeout(Some(ESPERA));
        let _ = tcp.set_write_timeout(Some(ESPERA));
        let _ = tcp.set_nodelay(true);
        let (ws, _) = tungstenite::client(format!("ws://127.0.0.1:{puerto}"), tcp)
            .map_err(|e| Fallo::red(e.to_string()))?;
        let mut obs = Obs { ws, siguiente: 0 };
        let hola = obs.leer_op(0)?;
        let mut identificar = json!({"rpcVersion": 1, "eventSubscriptions": 0});
        if let Some(a) = hola.get("authentication") {
            let clave = clave.ok_or_else(|| Fallo::red(t!("plus.obs_ws.needs_password")))?;
            let campo = |k: &str| a.get(k).and_then(Json::as_str).unwrap_or_default();
            identificar["authentication"] =
                autenticacion(clave, campo("salt"), campo("challenge")).into();
        }
        obs.enviar(1, identificar)?;
        obs.leer_op(2)?;
        Ok(obs)
    }

    fn enviar(&mut self, op: u8, d: Json) -> Result<(), Fallo> {
        let texto = json!({"op": op, "d": d}).to_string();
        self.ws.send(Message::text(texto)).map_err(Fallo::red)
    }

    fn leer(&mut self) -> Result<Json, Fallo> {
        loop {
            match self.ws.read().map_err(Fallo::red)? {
                Message::Text(t) => return serde_json::from_str(t.as_str()).map_err(Fallo::red),
                Message::Close(c) => {
                    let motivo = c.map(|c| c.reason.as_str().to_owned()).unwrap_or_default();
                    return Err(Fallo::red(t!("plus.obs_ws.closed", reason = motivo)));
                }
                _ => {}
            }
        }
    }

    /// Siguiente mensaje con ese `op` (descarta los demás, p. ej. eventos).
    fn leer_op(&mut self, op: u64) -> Result<Json, Fallo> {
        let limite = Instant::now() + ESPERA;
        loop {
            let m = self.leer()?;
            if m.get("op").and_then(Json::as_u64) == Some(op) {
                return Ok(m.get("d").cloned().unwrap_or(Json::Null));
            }
            if Instant::now() >= limite {
                return Err(Fallo::red(t!("plus.obs_ws.no_reply", op = op)));
            }
        }
    }

    /// Petición de obs-websocket (`StartRecord`, `SaveReplayBuffer`…): sus `responseData`.
    pub fn pedir(&mut self, tipo: &str, datos: Option<Json>) -> Result<Json, Fallo> {
        self.siguiente += 1;
        let id = self.siguiente.to_string();
        let mut d = json!({"requestType": tipo, "requestId": id});
        if let Some(datos) = datos {
            d["requestData"] = datos;
        }
        self.enviar(6, d)?;
        loop {
            let r = self.leer_op(7)?;
            if r.get("requestId").and_then(Json::as_str) != Some(id.as_str()) {
                continue;
            }
            let estado = r.get("requestStatus").cloned().unwrap_or(Json::Null);
            if estado.get("result").and_then(Json::as_bool) == Some(true) {
                return Ok(r.get("responseData").cloned().unwrap_or(Json::Null));
            }
            let codigo = estado.get("code").and_then(Json::as_i64);
            let comentario = estado
                .get("comment")
                .and_then(Json::as_str)
                .unwrap_or_default();
            return Err(Fallo {
                codigo,
                texto: t!(
                    "plus.obs_ws.rejected",
                    request = tipo,
                    code = codigo.unwrap_or(-1),
                    comment = comentario
                ),
            });
        }
    }

    /// `outputActive` de un `Get…Status`.
    pub fn activa(&mut self, tipo: &str) -> Result<bool, Fallo> {
        Ok(self
            .pedir(tipo, None)?
            .get("outputActive")
            .and_then(Json::as_bool)
            .unwrap_or(false))
    }
}

impl Drop for Obs {
    fn drop(&mut self) {
        let _ = self.ws.close(None);
        let _ = self.ws.flush();
    }
}

/// Conexión compartida: se reutiliza mientras OBS siga abierto.
static CONEXION: Mutex<Option<Obs>> = Mutex::new(None);

/// Ejecuta `f` con la conexión (la abre o la rehace una vez si se cortó). `Err` sin código si
/// obs-websocket está apagado o no responde: entonces toca usar los atajos.
pub fn con<T>(mut f: impl FnMut(&mut Obs) -> Result<T, Fallo>) -> Result<T, Fallo> {
    let mut guarda = CONEXION.lock().unwrap_or_else(|e| e.into_inner());
    for intento in 0..2 {
        if guarda.is_none() {
            let a = ajustes()
                .filter(|a| a.activo)
                .ok_or_else(|| Fallo::red(t!("plus.obs_ws.off_in_obs")))?;
            *guarda = Some(Obs::conectar(a.puerto, a.clave.as_deref())?);
        }
        let Some(obs) = guarda.as_mut() else {
            continue;
        };
        match f(obs) {
            // Error de red: conexión vieja (OBS se reinició); se rehace una vez.
            Err(e) if e.codigo.is_none() && intento == 0 => *guarda = None,
            r => return r,
        }
    }
    Err(Fallo::red(t!("plus.obs_ws.not_connected")))
}

/// Olvida la conexión (OBS cerrado).
pub fn soltar() {
    *CONEXION.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Tras abrir OBS: espera como mucho `limite` a que obs-websocket conteste con las escenas ya
/// cargadas. `false` si no llegó (apagado, con otra contraseña o OBS tardó demasiado).
pub fn esperar(limite: Duration) -> bool {
    let inicio = Instant::now();
    loop {
        match con(|o| o.pedir("GetSceneList", None)) {
            Ok(_) => return true,
            // Respondió que no: no va a cambiar esperando (salvo «aún cargando»).
            Err(e) if e.codigo.is_some_and(|c| c != NO_LISTO) => return true,
            Err(_) if inicio.elapsed() >= limite => return false,
            Err(_) => std::thread::sleep(Duration::from_millis(500)),
        }
    }
}

/// Servidor de obs-websocket de pega para las pruebas, sin contraseña, en `127.0.0.1`:
/// contesta cada petición con lo que diga `responder(tipo, datos)` → `(código, respuesta)`
/// (100 = bien). Atiende una conexión.
#[cfg(test)]
pub(crate) fn servidor_de_prueba(
    mut responder: impl FnMut(&str, &Json) -> (i64, Json) + Send + 'static,
) -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let puerto = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (tcp, _) = l.accept().unwrap();
        let mut ws = tungstenite::accept(tcp).unwrap();
        let enviar = |ws: &mut WebSocket<TcpStream>, v: Json| {
            ws.send(Message::text(v.to_string())).unwrap();
        };
        enviar(&mut ws, json!({"op": 0, "d": {"rpcVersion": 1}}));
        let _identificar = ws.read();
        enviar(&mut ws, json!({"op": 2, "d": {"negotiatedRpcVersion": 1}}));
        loop {
            let Ok(Message::Text(t)) = ws.read() else {
                return;
            };
            let m: Json = serde_json::from_str(t.as_str()).unwrap();
            let d = &m["d"];
            let tipo = d["requestType"].as_str().unwrap_or_default();
            let (codigo, datos) = responder(tipo, &d["requestData"]);
            let mut r = json!({"op": 7, "d": {"requestType": tipo, "requestId": d["requestId"],
                "requestStatus": {"result": codigo == 100, "code": codigo}}});
            if !datos.is_null() {
                r["d"]["responseData"] = datos;
            }
            enviar(&mut ws, r);
        }
    });
    puerto
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn autenticacion_como_obs_websocket() {
        // Calculado aparte con Python (hashlib + base64) siguiendo el protocolo 5.x.
        assert_eq!(
            autenticacion(
                "clave de prueba",
                "lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=",
                "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY="
            ),
            "CbJef6A1Wmy3BHK1x3pAlwFEAogIFlL4o1+6t4ccnrc="
        );
    }

    #[test]
    fn lee_y_enciende_la_configuracion() {
        let apagado = json!({"alerts_enabled": false, "auth_required": true, "first_load": false,
                             "server_enabled": false, "server_password": "abc", "server_port": 4460});
        assert_eq!(
            ajustes_de(&apagado),
            Ajustes {
                activo: false,
                puerto: 4460,
                clave: Some("abc".into())
            }
        );
        let mut j = apagado.clone();
        let mut nueva = || "nueva".to_owned();
        assert!(encender_en(&mut j, &mut nueva));
        assert_eq!(j["server_password"], "abc");
        assert_eq!(j["server_port"], 4460);
        assert!(ajustes_de(&j).activo);
        assert!(!encender_en(&mut j, &mut nueva));

        // Sin archivo o sin contraseña: se crea una y se pide siempre.
        let mut j = Json::Null;
        assert!(encender_en(&mut j, &mut nueva));
        assert_eq!(
            ajustes_de(&j),
            Ajustes {
                activo: true,
                puerto: 4455,
                clave: Some("nueva".into())
            }
        );
        assert_eq!(j["first_load"], false);
        // Sin autenticación no se manda contraseña.
        let sin = json!({"server_enabled": true, "auth_required": false, "server_password": "x"});
        assert_eq!(ajustes_de(&sin).clave, None);
    }

    /// Servidor de pega con el protocolo de obs-websocket 5 en 127.0.0.1.
    fn servidor_falso(clave: &'static str) -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let puerto = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (tcp, _) = l.accept().unwrap();
            let mut ws = tungstenite::accept(tcp).unwrap();
            let (sal, reto) = ("c2Fs", "cmV0bw==");
            let enviar = |ws: &mut WebSocket<TcpStream>, v: Json| {
                ws.send(Message::text(v.to_string())).unwrap();
            };
            let leer = |ws: &mut WebSocket<TcpStream>| -> Json {
                loop {
                    if let Message::Text(t) = ws.read().unwrap() {
                        return serde_json::from_str(t.as_str()).unwrap();
                    }
                }
            };
            enviar(
                &mut ws,
                json!({"op": 0, "d": {"rpcVersion": 1, "authentication": {"salt": sal, "challenge": reto}}}),
            );
            let id = leer(&mut ws);
            assert_eq!(id["op"], 1);
            if id["d"]["authentication"] != autenticacion(clave, sal, reto) {
                ws.close(None).unwrap();
                let _ = ws.flush();
                return;
            }
            enviar(&mut ws, json!({"op": 2, "d": {"negotiatedRpcVersion": 1}}));
            let mut grabando = false;
            loop {
                let Ok(Message::Text(t)) = ws.read() else {
                    return;
                };
                let m: Json = serde_json::from_str(t.as_str()).unwrap();
                let d = &m["d"];
                // Un evento cualquiera antes de la respuesta: el cliente debe saltarlo.
                enviar(
                    &mut ws,
                    json!({"op": 5, "d": {"eventType": "Otro", "eventIntent": 1}}),
                );
                let (ok, codigo, datos) = match d["requestType"].as_str().unwrap() {
                    "GetRecordStatus" => (true, 100, json!({"outputActive": grabando})),
                    "StartRecord" if grabando => (false, YA_EN_MARCHA, Json::Null),
                    "StartRecord" => {
                        grabando = true;
                        (true, 100, Json::Null)
                    }
                    _ => (false, 204, Json::Null),
                };
                let mut r = json!({"op": 7, "d": {"requestType": d["requestType"],
                    "requestId": d["requestId"],
                    "requestStatus": {"result": ok, "code": codigo}}});
                if !datos.is_null() {
                    r["d"]["responseData"] = datos;
                }
                enviar(&mut ws, r);
            }
        });
        puerto
    }

    #[test]
    fn habla_con_obs_websocket() {
        let puerto = servidor_falso("secreta");
        let mut obs = Obs::conectar(puerto, Some("secreta")).unwrap();
        assert!(!obs.activa("GetRecordStatus").unwrap());
        obs.pedir("StartRecord", None).unwrap();
        assert!(obs.activa("GetRecordStatus").unwrap());
        let e = obs.pedir("StartRecord", None).unwrap_err();
        assert_eq!(e.codigo, Some(YA_EN_MARCHA));
        assert_eq!(obs.pedir("Inventada", None).unwrap_err().codigo, Some(204));
    }

    #[test]
    fn contrasena_mala_no_conecta() {
        let puerto = servidor_falso("secreta");
        assert!(Obs::conectar(puerto, Some("otra")).is_err());
        let puerto = servidor_falso("secreta");
        assert!(Obs::conectar(puerto, None).is_err());
    }
}
