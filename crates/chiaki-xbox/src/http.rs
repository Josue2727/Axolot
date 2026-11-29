//! Pedidos HTTP con ureq: devuelven el código y el cuerpo también cuando el servidor responde
//! con error (Microsoft explica el motivo en el cuerpo, por ejemplo `authorization_pending`).
//!
//! El log solo lleva el paso, el código HTTP y el tiempo: nunca URLs con datos, cabeceras ni
//! cuerpos (los de error pasan por [`sin_datos`]).

use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::{Error, Result};

const ESPERA: Duration = Duration::from_secs(15);

/// Los pedidos seguidos reusan la conexión (TCP y TLS): la cadena de tokens, el arranque de la
/// sesión y el sondeo hacen muchos pedidos a los mismos servidores, y cada conexión nueva
/// cuesta varios viajes de ida y vuelta. Después de esto sin pedidos se empieza con conexiones
/// nuevas: el servidor pudo cerrar las viejas, y un POST sobre una conexión cerrada que ya
/// salió no se reintenta.
const REUSAR_HASTA: Duration = Duration::from_secs(20);

/// El agente compartido y cuándo se usó por última vez.
static AGENTE: Mutex<Option<(ureq::Agent, Instant)>> = Mutex::new(None);

/// Respuesta cruda: código HTTP y cuerpo como texto.
pub(crate) struct Respuesta {
    pub codigo: u16,
    pub cuerpo: String,
}

impl Respuesta {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.codigo)
    }

    /// El cuerpo como JSON, o [`Error::Formato`] si no lo es.
    pub fn json<T: serde::de::DeserializeOwned>(&self) -> Result<T> {
        serde_json::from_str(&self.cuerpo).map_err(|e| Error::Formato(e.to_string()))
    }

    /// [`Error::Http`] con un resumen corto del cuerpo, sin ids ni tokens ([`sin_datos`]).
    pub fn error(&self) -> Error {
        let detalle: String = sin_datos(&self.cuerpo).chars().take(200).collect();
        Error::Http {
            codigo: self.codigo,
            detalle,
        }
    }
}

/// Tapa en un texto de error lo que podría identificar a la persona o dar acceso: tokens
/// (`eyJ…`, `M.C5_…`, cualquier palabra larga) e ids hexadecimales como el de la consola o el
/// de la sesión. Deja las palabras y los códigos cortos que explican el error.
pub(crate) fn sin_datos(texto: &str) -> String {
    let mut salida = String::with_capacity(texto.len());
    let mut palabra = String::new();
    let cerrar = |palabra: &mut String, salida: &mut String| {
        let hex = palabra.chars().filter(char::is_ascii_hexdigit).count();
        let digitos = palabra.chars().filter(char::is_ascii_digit).count();
        let largo = palabra.chars().count();
        let id = largo >= 12 && hex == palabra.chars().filter(|c| *c != '-').count() && digitos > 0;
        if largo >= 40 || id {
            salida.push_str("[…]");
        } else {
            salida.push_str(palabra);
        }
        palabra.clear();
    };
    for c in texto.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~' | '+' | '/' | '=') {
            palabra.push(c);
        } else {
            cerrar(&mut palabra, &mut salida);
            salida.push(c);
        }
    }
    cerrar(&mut palabra, &mut salida);
    salida
}

fn agente() -> ureq::Agent {
    let mut guardado = AGENTE.lock().unwrap_or_else(|e| e.into_inner());
    let ahora = Instant::now();
    match guardado.as_mut() {
        Some((agente, ultimo)) if ahora.duration_since(*ultimo) < REUSAR_HASTA => {
            *ultimo = ahora;
            agente.clone()
        }
        _ => {
            let agente = ureq::AgentBuilder::new().timeout(ESPERA).build();
            *guardado = Some((agente.clone(), ahora));
            agente
        }
    }
}

fn enviar(pedido: ureq::Request, cuerpo: Option<(&str, &str)>, que: &str) -> Result<Respuesta> {
    let inicio = Instant::now();
    let resultado = match cuerpo {
        Some((tipo, texto)) => pedido.set("Content-Type", tipo).send_string(texto),
        None => pedido.call(),
    };
    let respuesta = match resultado {
        Ok(r) => r,
        Err(ureq::Error::Status(_, r)) => r,
        Err(ureq::Error::Transport(t)) => {
            tracing::warn!(
                "xbox: {que} failed after {} ms: network error ({})",
                inicio.elapsed().as_millis(),
                t.kind()
            );
            return Err(Error::Red(t.to_string()));
        }
    };
    let codigo = respuesta.status();
    let cuerpo = respuesta
        .into_string()
        .map_err(|e| Error::Red(e.to_string()))?;
    tracing::debug!(
        "xbox: {que} → HTTP {codigo} in {} ms",
        inicio.elapsed().as_millis()
    );
    Ok(Respuesta { codigo, cuerpo })
}

/// POST con cuerpo `application/x-www-form-urlencoded`.
pub(crate) fn post_form(url: &str, cuerpo: &str, que: &str) -> Result<Respuesta> {
    let pedido = agente()
        .post(url)
        .set("Cache-Control", "no-store, must-revalidate, no-cache");
    enviar(
        pedido,
        Some(("application/x-www-form-urlencoded", cuerpo)),
        que,
    )
}

/// POST con cuerpo JSON y cabeceras extra.
pub(crate) fn post_json(
    url: &str,
    cabeceras: &[(&str, &str)],
    cuerpo: &serde_json::Value,
    que: &str,
) -> Result<Respuesta> {
    let mut pedido = agente().post(url).set("Accept", "application/json");
    for (nombre, valor) in cabeceras {
        pedido = pedido.set(nombre, valor);
    }
    enviar(pedido, Some(("application/json", &cuerpo.to_string())), que)
}

/// GET con cabeceras extra.
pub(crate) fn get(url: &str, cabeceras: &[(&str, &str)], que: &str) -> Result<Respuesta> {
    let mut pedido = agente().get(url).set("Accept", "application/json");
    for (nombre, valor) in cabeceras {
        pedido = pedido.set(nombre, valor);
    }
    enviar(pedido, None, que)
}

/// DELETE con cabeceras extra.
pub(crate) fn delete(url: &str, cabeceras: &[(&str, &str)], que: &str) -> Result<Respuesta> {
    let mut pedido = agente().delete(url);
    for (nombre, valor) in cabeceras {
        pedido = pedido.set(nombre, valor);
    }
    enviar(pedido, None, que)
}

/// Codifica un valor para `application/x-www-form-urlencoded`.
pub(crate) fn codificar(valor: &str) -> String {
    let mut salida = String::with_capacity(valor.len());
    for b in valor.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                salida.push(b as char)
            }
            b' ' => salida.push('+'),
            _ => salida.push_str(&format!("%{b:02X}")),
        }
    }
    salida
}

#[cfg(test)]
mod pruebas {
    use super::{codificar, get, post_json, sin_datos};
    use crate::falso::Servidor;

    #[test]
    fn los_pedidos_seguidos_usan_la_misma_conexion() {
        let servidor =
            Servidor::con_conexiones_vivas(|p| (200, format!(r#"{{"ruta":"{}"}}"#, p.ruta)));
        for i in 0..3 {
            let r = get(&format!("{}/estado/{i}", servidor.url), &[], "state").unwrap();
            assert_eq!(r.cuerpo, format!(r#"{{"ruta":"/estado/{i}"}}"#));
        }
        let r = post_json(
            &format!("{}/sdp", servidor.url),
            &[],
            &serde_json::json!({ "sdp": "v=0" }),
            "offer",
        )
        .unwrap();
        assert!(r.ok());
        assert_eq!(servidor.pedidos().len(), 4);
        assert_eq!(servidor.pedidos()[3].json()["sdp"], "v=0");
        assert_eq!(servidor.conexiones(), 1);
    }

    #[test]
    fn los_errores_no_llevan_ids_ni_tokens() {
        let cuerpo = r#"{"code":"NoPlayableConsole","message":"Server F4001A2B3C4D5E6F is off","sessionId":"0c1d2e3f-4a5b-6c7d-8e9f-a0b1c2d3e4f5","token":"eyJhbGciOiJSUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJ4In0.c2lnbmF0dXJh"}"#;
        let limpio = sin_datos(cuerpo);
        assert!(limpio.contains("NoPlayableConsole"), "{limpio}");
        assert!(limpio.contains("is off"), "{limpio}");
        for secreto in ["F4001A2B3C4D5E6F", "0c1d2e3f", "eyJ"] {
            assert!(!limpio.contains(secreto), "{limpio}");
        }
        // Palabras y códigos cortos se quedan.
        assert_eq!(
            sin_datos("invalid_grant: AADSTS70000 expired"),
            "invalid_grant: AADSTS70000 expired"
        );
        assert_eq!(sin_datos("XErr 2148916233"), "XErr 2148916233");
    }

    #[test]
    fn codifica_como_un_formulario() {
        assert_eq!(
            codificar("xboxlive.signin openid"),
            "xboxlive.signin+openid"
        );
        assert_eq!(codificar("a:b/c=d&e"), "a%3Ab%2Fc%3Dd%26e");
        assert_eq!(codificar("M.C5_x-y~"), "M.C5_x-y~");
    }
}
