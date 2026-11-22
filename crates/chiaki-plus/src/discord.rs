// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Cliente mínimo de Discord RPC por IPC (`\\.\pipe\discord-ipc-N`): lo sirven Discord,
//! Vesktop con arRPC o Serein. Tramas: `op` (u32 LE) + longitud (u32 LE) + JSON.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};

use serde_json::{json, Value as Json};

pub const OP_HANDSHAKE: u32 = 0;
pub const OP_FRAME: u32 = 1;
pub const OP_CLOSE: u32 = 2;

pub fn trama(op: u32, j: &Json) -> Vec<u8> {
    let cuerpo = j.to_string().into_bytes();
    let mut v = Vec::with_capacity(8 + cuerpo.len());
    v.extend_from_slice(&op.to_le_bytes());
    v.extend_from_slice(&(cuerpo.len() as u32).to_le_bytes());
    v.extend_from_slice(&cuerpo);
    v
}

pub fn leer_trama(r: &mut impl Read) -> io::Result<(u32, Json)> {
    let mut cab = [0u8; 8];
    r.read_exact(&mut cab)?;
    let op = u32::from_le_bytes([cab[0], cab[1], cab[2], cab[3]]);
    let n = u32::from_le_bytes([cab[4], cab[5], cab[6], cab[7]]) as usize;
    if n > 1 << 20 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "trama de Discord demasiado grande",
        ));
    }
    let mut cuerpo = vec![0u8; n];
    r.read_exact(&mut cuerpo)?;
    let j = serde_json::from_slice(&cuerpo)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok((op, j))
}

/// Lo que se muestra en el perfil.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actividad {
    /// Primera línea (el juego).
    pub detalles: String,
    /// Segunda línea (modo: Remote Play 1080p60, capturadora…).
    pub estado: String,
    /// Inicio de la sesión (segundos Unix) para el contador.
    pub inicio: u64,
    /// Clave de imagen subida a la aplicación de Discord (o URL https).
    pub imagen: Option<String>,
    pub texto_imagen: Option<String>,
}

fn recortar(s: &str) -> String {
    // Discord exige 2..=128 caracteres.
    let mut t: String = s.chars().take(128).collect();
    while t.chars().count() < 2 {
        t.push(' ');
    }
    t
}

pub fn actividad_json(a: &Actividad) -> Json {
    let mut j = json!({
        "details": recortar(&a.detalles),
        "state": recortar(&a.estado),
        "timestamps": { "start": a.inicio },
        "instance": false,
    });
    if let Some(img) = &a.imagen {
        let mut assets = json!({ "large_image": img });
        if let Some(t) = &a.texto_imagen {
            assets["large_text"] = json!(recortar(t));
        }
        j["assets"] = assets;
    }
    j
}

pub struct Cliente {
    tubo: File,
    nonce: u64,
}

impl Cliente {
    /// Conecta con el primer servidor IPC disponible y hace el saludo.
    pub fn conectar(app_id: &str) -> io::Result<Cliente> {
        let mut ultimo = io::Error::new(io::ErrorKind::NotFound, "Discord no está abierto");
        for i in 0..10 {
            match OpenOptions::new()
                .read(true)
                .write(true)
                .open(format!(r"\\.\pipe\discord-ipc-{i}"))
            {
                Ok(mut tubo) => {
                    tubo.write_all(&trama(OP_HANDSHAKE, &json!({"v": 1, "client_id": app_id})))?;
                    let (op, j) = leer_trama(&mut tubo)?;
                    if op == OP_CLOSE || j.get("evt").and_then(Json::as_str) == Some("ERROR") {
                        return Err(io::Error::other(format!(
                            "Discord rechazó la conexión: {j}"
                        )));
                    }
                    return Ok(Cliente { tubo, nonce: 0 });
                }
                Err(e) => ultimo = e,
            }
        }
        Err(ultimo)
    }

    /// Pone (o borra con `None`) la actividad.
    pub fn poner(&mut self, a: Option<&Actividad>) -> io::Result<()> {
        self.nonce += 1;
        let j = json!({
            "cmd": "SET_ACTIVITY",
            "args": { "pid": std::process::id(), "activity": a.map(actividad_json) },
            "nonce": self.nonce.to_string(),
        });
        self.tubo.write_all(&trama(OP_FRAME, &j))?;
        let (op, r) = leer_trama(&mut self.tubo)?;
        if op == OP_CLOSE || r.get("evt").and_then(Json::as_str) == Some("ERROR") {
            return Err(io::Error::other(format!("Discord: {r}")));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tramas_ida_y_vuelta() {
        let j = json!({"v": 1, "client_id": "123"});
        let t = trama(OP_HANDSHAKE, &j);
        assert_eq!(&t[..4], &[0, 0, 0, 0]);
        assert_eq!(
            u32::from_le_bytes([t[4], t[5], t[6], t[7]]) as usize,
            t.len() - 8
        );
        assert_eq!(leer_trama(&mut &t[..]).unwrap(), (OP_HANDSHAKE, j));
        let mala = [1u8, 0, 0, 0, 255, 255, 255, 255];
        assert!(leer_trama(&mut &mala[..]).is_err());
    }

    #[test]
    fn arma_la_actividad() {
        let a = Actividad {
            detalles: "Grand Theft Auto VI".into(),
            estado: "Remote Play · 1080p60".into(),
            inicio: 1_795_400_000,
            imagen: Some("ps5".into()),
            texto_imagen: Some("PS5".into()),
        };
        let j = actividad_json(&a);
        assert_eq!(j["details"], "Grand Theft Auto VI");
        assert_eq!(j["timestamps"]["start"], 1_795_400_000u64);
        assert_eq!(j["assets"]["large_image"], "ps5");
        let corto = actividad_json(&Actividad {
            detalles: "X".into(),
            imagen: None,
            ..a
        });
        assert_eq!(corto["details"], "X ");
        assert!(corto.get("assets").is_none());
    }
}
