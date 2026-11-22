// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Discord Rich Presence durante el stream. Como GTA-VI-RPC, pero para cualquier juego: se
//! pregunta a la consola qué corre (cada 20 s), se busca ese juego en el catálogo público
//! de Discord y se publica con su ID oficial → Discord muestra «Jugando a <juego>» con su
//! icono. Si Discord no conoce el juego (o estás en el menú) se usa el ID propio de
//! Ajustes › Extras, si lo hay; si no, no se muestra nada.

use std::net::IpAddr;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, SystemTime};

use crate::catalogo::{Catalogo, Entrada};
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

pub struct Presencia {
    tx: Sender<Orden>,
}

const SONDEO: Duration = Duration::from_secs(20);

/// Qué publicar: con qué aplicación de Discord y qué actividad. `None` = nada.
pub fn plan(
    juego: Option<&Juego>,
    oficial: Option<&Entrada>,
    propio: Option<&str>,
    ps5: bool,
    modo: &str,
    inicio: u64,
) -> Option<(String, Actividad)> {
    let consola = if ps5 {
        "PlayStation 5"
    } else {
        "PlayStation 4"
    };
    if let Some(e) = oficial {
        // Discord ya pone «Jugando a <juego>» con el nombre de la aplicación.
        return Some((
            e.id.clone(),
            Actividad {
                detalles: format!("En {consola}"),
                estado: modo.to_owned(),
                inicio,
                imagen: e.url_icono(),
                texto_imagen: Some(e.nombre.clone()),
            },
        ));
    }
    let id = propio?.trim();
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some((
        id.to_owned(),
        Actividad {
            detalles: juego.map_or_else(
                || format!("En el menú de la {consola}"),
                |j| j.titulo.clone(),
            ),
            estado: modo.to_owned(),
            inicio,
            imagen: Some("ps5".into()),
            texto_imagen: Some(consola.into()),
        },
    ))
}

impl Presencia {
    /// `app_id_propio`: aplicación propia (opcional) para el menú y juegos que Discord no
    /// conoce.
    pub fn nueva(app_id_propio: String) -> Presencia {
        let propio = Some(app_id_propio.trim().to_owned()).filter(|s| !s.is_empty());
        let (tx, rx) = channel::<Orden>();
        let _ = std::thread::Builder::new()
            .name("plus-discord".into())
            .spawn(move || {
                let mut catalogo: Option<Catalogo> = None;
                let mut cliente: Option<(String, Cliente)> = None;
                let mut sesion: Option<(Option<IpAddr>, bool, String, u64)> = None;
                let mut mostrado: Option<(String, Actividad)> = None;
                let mut aviso_dado = false;
                let mut ultimo_juego: Option<String> = None;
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
                            if let Some((_, mut c)) = cliente.take() {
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
                    // Sin IP (capturadora): se busca la consola en la red.
                    if ip.is_none() {
                        *ip = consola::buscar(*ps5);
                    }
                    let juego = ip.and_then(|ip| consola::juego_en_curso(ip, *ps5));
                    let titulo = juego.as_ref().map(|j| j.titulo.clone());
                    if titulo != ultimo_juego {
                        tracing::info!(
                            "plus: la consola dice: {}",
                            titulo.as_deref().unwrap_or("en el menú")
                        );
                        ultimo_juego = titulo;
                    }
                    let cat = catalogo.get_or_insert_with(crate::catalogo::cargar);
                    let oficial = juego.as_ref().and_then(|j| cat.buscar(&j.titulo));
                    let nuevo = plan(
                        juego.as_ref(),
                        oficial,
                        propio.as_deref(),
                        *ps5,
                        modo,
                        *inicio,
                    );
                    if mostrado == nuevo {
                        continue;
                    }
                    let Some((app, actividad)) = nuevo else {
                        // Nada que mostrar (menú sin ID propio, juego desconocido).
                        if let Some((_, mut c)) = cliente.take() {
                            let _ = c.poner(None);
                        }
                        mostrado = None;
                        continue;
                    };
                    // Otro juego = otra aplicación de Discord: hay que volver a saludar.
                    if cliente.as_ref().is_some_and(|(id, _)| *id != app) {
                        if let Some((_, mut c)) = cliente.take() {
                            let _ = c.poner(None);
                        }
                    }
                    if cliente.is_none() {
                        match Cliente::conectar(&app) {
                            Ok(c) => cliente = Some((app.clone(), c)),
                            Err(e) => {
                                if !aviso_dado {
                                    tracing::info!("plus: Discord RPC no disponible: {e}");
                                    aviso_dado = true;
                                }
                                continue;
                            }
                        }
                    }
                    if let Some((_, c)) = cliente.as_mut() {
                        match c.poner(Some(&actividad)) {
                            Ok(()) => {
                                tracing::info!(
                                    "plus: Discord muestra «{}» ({}, app {app})",
                                    actividad.texto_imagen.as_deref().unwrap_or_default(),
                                    actividad.estado
                                );
                                mostrado = Some((app, actividad));
                            }
                            Err(e) => {
                                tracing::warn!("plus: Discord RPC: {e}");
                                cliente = None;
                            }
                        }
                    }
                }
            });
        Presencia { tx }
    }

    /// `ip = None`: la consola se busca en la red (modo capturadora).
    pub fn sesion_iniciada(&self, ip: Option<IpAddr>, ps5: bool, modo: String) {
        let _ = self.tx.send(Orden::Inicio { ip, ps5, modo });
    }

    pub fn sesion_terminada(&self) {
        let _ = self.tx.send(Orden::Fin);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gta() -> Entrada {
        Entrada {
            id: "1445160676522856458".into(),
            nombre: "Grand Theft Auto VI".into(),
            icono: Some("251322eb2a778edc62ecce8d791e3701".into()),
        }
    }

    #[test]
    fn usa_el_id_oficial_del_juego() {
        let j = Juego {
            titulo: "Grand Theft Auto VI".into(),
            id: Some("PPSA01547".into()),
        };
        let (app, a) = plan(Some(&j), Some(&gta()), Some("999"), true, "Remote Play", 5).unwrap();
        assert_eq!(app, "1445160676522856458");
        assert_eq!(a.detalles, "En PlayStation 5");
        assert_eq!(a.texto_imagen.as_deref(), Some("Grand Theft Auto VI"));
        assert!(a
            .imagen
            .unwrap()
            .starts_with("https://cdn.discordapp.com/app-icons/"));
    }

    #[test]
    fn sin_juego_conocido_usa_el_id_propio_o_nada() {
        let j = Juego {
            titulo: "Juego Raro".into(),
            id: None,
        };
        let (app, a) = plan(Some(&j), None, Some("123"), true, "Capturadora HDMI", 5).unwrap();
        assert_eq!(app, "123");
        assert_eq!(a.detalles, "Juego Raro");
        assert_eq!(a.imagen.as_deref(), Some("ps5"));
        let (_, menu) = plan(None, None, Some("123"), true, "x", 5).unwrap();
        assert_eq!(menu.detalles, "En el menú de la PlayStation 5");
        assert!(plan(Some(&j), None, None, true, "x", 5).is_none());
        assert!(plan(None, None, Some("no-numerico"), true, "x", 5).is_none());
    }
}

#[cfg(test)]
mod comprobacion_local {
    /// Baja la lista real de Discord, busca GTA VI y saluda a Discord (Serein/Vesktop) con
    /// su ID oficial. Solo borra la actividad: no publica nada. `--ignored`.
    #[test]
    #[ignore]
    fn catalogo_real_y_saludo_a_discord() {
        let c = crate::catalogo::cargar();
        assert!(c.len() > 10_000, "catálogo con {} nombres", c.len());
        let gta = c
            .buscar("Grand Theft Auto VI")
            .expect("GTA VI en el catálogo");
        assert_eq!(gta.id, "1445160676522856458");
        let mut cli = crate::discord::Cliente::conectar(&gta.id).expect("saludo a Discord");
        cli.poner(None).expect("borrar actividad");
        println!(
            "catálogo {} nombres; Discord aceptó el ID de GTA VI",
            c.len()
        );
    }
}
