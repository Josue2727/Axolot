//! Pedidos HTTP con ureq: devuelven el código y el cuerpo también cuando el servidor responde
//! con error (Microsoft explica el motivo en el cuerpo, por ejemplo `authorization_pending`).

use std::time::Duration;

use crate::{Error, Result};

const ESPERA: Duration = Duration::from_secs(15);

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

    /// [`Error::Http`] con un resumen corto del cuerpo (nunca trae tokens: es un error).
    pub fn error(&self) -> Error {
        let detalle: String = self.cuerpo.chars().take(200).collect();
        Error::Http {
            codigo: self.codigo,
            detalle,
        }
    }
}

fn agente() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(ESPERA).build()
}

fn enviar(pedido: ureq::Request, cuerpo: Option<(&str, &str)>, que: &str) -> Result<Respuesta> {
    let resultado = match cuerpo {
        Some((tipo, texto)) => pedido.set("Content-Type", tipo).send_string(texto),
        None => pedido.call(),
    };
    let respuesta = match resultado {
        Ok(r) => r,
        Err(ureq::Error::Status(_, r)) => r,
        Err(ureq::Error::Transport(t)) => return Err(Error::Red(t.to_string())),
    };
    let codigo = respuesta.status();
    let cuerpo = respuesta
        .into_string()
        .map_err(|e| Error::Red(e.to_string()))?;
    tracing::debug!("xbox: {que} → HTTP {codigo}");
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
    use super::codificar;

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
