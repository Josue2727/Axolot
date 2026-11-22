// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Discord Rich Presence durante el stream: «Jugando a PlayStation 5 — Grand Theft Auto VI»
//! con el contador de tiempo. El juego se pregunta a la consola cada 20 s.

use std::net::IpAddr;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, SystemTime};

use crate::consola::{self, Juego};
use crate::discord::{Actividad, Cliente};

enum Orden {
    Inicio {
        ip: Option<IpAddr>,
        ps5: bool,
        modo: String,
    },
    Fin,
}

/// Hilo de presencia. Si no hay ID de aplicación no hace nada.
pub struct Presencia {
    tx: Option<Sender<Orden>>,
}

const SONDEO: Duration = Duration::from_secs(20);

/// Texto de la primera línea.
pub fn detalles(juego: Option<&Juego>) -> String {
    juego.map_or_else(|| "En el menú de la PS5".to_owned(), |j| j.titulo.clone())
}

impl Presencia {
    pub fn nueva(app_id: String) -> Presencia {
        let app_id = app_id.trim().to_owned();
        if app_id.is_empty() || !app_id.chars().all(|c| c.is_ascii_digit()) {
            tracing::info!("plus: Discord Rich Presence sin ID de aplicación: desactivado");
            return Presencia { tx: None };
        }
        let (tx, rx) = channel::<Orden>();
        let _ = std::thread::Builder::new()
            .name("plus-discord".into())
            .spawn(move || {
                let mut cliente: Option<Cliente> = None;
                let mut sesion: Option<(Option<IpAddr>, bool, String, u64)> = None;
                let mut mostrado: Option<Actividad> = None;
                let mut aviso_dado = false;
                loop {
                    match rx.recv_timeout(SONDEO) {
                        Ok(Orden::Inicio { ip, ps5, modo }) => {
                            let ahora = SystemTime::now()
                                .duration_since(SystemTime::UNIX_EPOCH)
                                .map_or(0, |d| d.as_secs());
                            sesion = Some((ip, ps5, modo, ahora));
                            mostrado = None;
                        }
                        Ok(Orden::Fin) => {
                            sesion = None;
                            mostrado = None;
                            if let Some(mut c) = cliente.take() {
                                let _ = c.poner(None);
                            }
                            continue;
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                    let Some((ip, ps5, modo, inicio)) = &mut sesion else {
                        continue;
                    };
                    // Sin IP (capturadora): se busca la consola en la red de vez en cuando.
                    if ip.is_none() {
                        *ip = consola::buscar(*ps5);
                    }
                    let juego = ip.and_then(|ip| consola::juego_en_curso(ip, *ps5));
                    let a = Actividad {
                        detalles: detalles(juego.as_ref()),
                        estado: modo.clone(),
                        inicio: *inicio,
                        imagen: Some("ps5".into()),
                        texto_imagen: Some(
                            if *ps5 {
                                "PlayStation 5"
                            } else {
                                "PlayStation 4"
                            }
                            .into(),
                        ),
                    };
                    if mostrado.as_ref() == Some(&a) {
                        continue;
                    }
                    if cliente.is_none() {
                        match Cliente::conectar(&app_id) {
                            Ok(c) => cliente = Some(c),
                            Err(e) => {
                                if !aviso_dado {
                                    tracing::info!("plus: Discord RPC no disponible: {e}");
                                    aviso_dado = true;
                                }
                                continue;
                            }
                        }
                    }
                    if let Some(c) = cliente.as_mut() {
                        match c.poner(Some(&a)) {
                            Ok(()) => {
                                tracing::info!(
                                    "plus: Discord muestra «{}» ({})",
                                    a.detalles,
                                    a.estado
                                );
                                mostrado = Some(a);
                            }
                            Err(e) => {
                                tracing::warn!("plus: Discord RPC: {e}");
                                cliente = None;
                            }
                        }
                    }
                }
            });
        Presencia { tx: Some(tx) }
    }

    /// `ip = None`: la consola se busca en la red (modo capturadora).
    pub fn sesion_iniciada(&self, ip: Option<IpAddr>, ps5: bool, modo: String) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(Orden::Inicio { ip, ps5, modo });
        }
    }

    pub fn sesion_terminada(&self) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(Orden::Fin);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texto_segun_el_juego() {
        assert_eq!(detalles(None), "En el menú de la PS5");
        let j = Juego {
            titulo: "Astro Bot".into(),
            id: None,
        };
        assert_eq!(detalles(Some(&j)), "Astro Bot");
        assert!(Presencia::nueva(String::new()).tx.is_none());
        assert!(Presencia::nueva("no-numerico".into()).tx.is_none());
    }
}
