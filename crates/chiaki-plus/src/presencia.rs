// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Discord Rich Presence durante el stream. Como GTA-VI-RPC, pero para cualquier juego: se
//! pregunta a la consola qué corre (cada 20 s), se busca ese juego en el catálogo público
//! de Discord y se publica con su ID oficial → Discord muestra «Jugando a <juego>» con su
//! icono. Si Discord no conoce el juego (o estás en el menú) se usa el ID propio de
//! Ajustes › Extras, si lo hay; si no, no se muestra nada.
//!
//! La PS5 con firmware reciente ya no dice qué juego corre: entonces se muestra el juego fijo
//! de Ajustes (por defecto Grand Theft Auto VI), como hace GTA-VI-RPC con PS-WRAP.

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

/// Lo que se ve en el campo vacío del ajuste `plus/discord_juego` (en el idioma actual).
pub fn pista_juego() -> &'static str {
    chiaki_i18n::t!("plus.presence.game_hint")
}

/// Juego fijo según el ajuste `plus/discord_juego`: vacío, «-» o «ninguno» = ninguno (solo
/// lo que diga la consola). Antes el vacío era GTA VI, y así salía para todo el mundo.
pub fn juego_fijo_de(ajuste: &str) -> Option<String> {
    match ajuste.trim() {
        "" | "-" => None,
        t if t.eq_ignore_ascii_case("ninguno") => None,
        t => Some(t.to_owned()),
    }
}

/// Primera línea con más gracia para algunos juegos (como GTA-VI-RPC).
fn frase(juego: &str) -> Option<&'static str> {
    match juego {
        "Grand Theft Auto VI" => Some("Explorando Vice City"),
        _ => None,
    }
}

/// Qué publicar: con qué aplicación de Discord y qué actividad. `None` = nada.
pub fn plan(
    juego: Option<&Juego>,
    oficial: Option<&Entrada>,
    propio: Option<&str>,
    ps5: bool,
    modo: &str,
    inicio: u64,
) -> Option<(String, Actividad)> {
    let (consola, corto) = if ps5 {
        ("PlayStation 5", "PS5")
    } else {
        ("PlayStation 4", "PS4")
    };
    if let Some(e) = oficial {
        // Discord ya pone «Jugando a <juego>» con el nombre de la aplicación.
        return Some((
            e.id.clone(),
            Actividad {
                detalles: frase(&e.nombre).map_or_else(|| format!("En {consola}"), str::to_owned),
                estado: format!("{corto} · {modo}"),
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
    /// conoce. `juego_fijo`: el que se muestra si la consola no dice ninguno
    /// (ver [`juego_fijo_de`]).
    pub fn nueva(app_id_propio: String, juego_fijo: Option<String>) -> Presencia {
        let propio = Some(app_id_propio.trim().to_owned()).filter(|s| !s.is_empty());
        let fijo = juego_fijo.map(|titulo| Juego { titulo, id: None });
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
                            crate::clips::poner_juego(None);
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
                    let de_consola = ip.and_then(|ip| consola::juego_en_curso(ip, *ps5));
                    let titulo = de_consola.as_ref().map(|j| j.titulo.clone());
                    if titulo != ultimo_juego || mostrado.is_none() {
                        tracing::info!(
                            "plus: console reports: {}",
                            titulo.as_deref().unwrap_or(match &fijo {
                                Some(_) => "nothing (showing the fixed game from Settings)",
                                None => "in the menu",
                            })
                        );
                        ultimo_juego = titulo;
                    }
                    let juego = de_consola.or_else(|| fijo.clone());
                    // Extra: para nombrar los clips con el juego.
                    crate::clips::poner_juego(juego.as_ref().map(|j| j.titulo.clone()));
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
                                    tracing::info!("plus: Discord RPC unavailable: {e}");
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
                                    "plus: Discord shows '{}' ({}, app {app})",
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
        // Como GTA-VI-RPC.
        assert_eq!(a.detalles, "Explorando Vice City");
        assert_eq!(a.estado, "PS5 · Remote Play");
        let otro = Entrada {
            id: "1".into(),
            nombre: "Astro Bot".into(),
            icono: None,
        };
        let (_, a2) = plan(None, Some(&otro), None, false, "Capturadora", 5).unwrap();
        assert_eq!(a2.detalles, "En PlayStation 4");
        assert_eq!(a2.estado, "PS4 · Capturadora");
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

    #[test]
    fn juego_fijo_como_gta_vi_rpc() {
        assert_eq!(juego_fijo_de(""), None);
        assert_eq!(juego_fijo_de("  "), None);
        assert_eq!(
            juego_fijo_de("Grand Theft Auto VI").as_deref(),
            Some("Grand Theft Auto VI")
        );
        assert_eq!(juego_fijo_de("Astro Bot ").as_deref(), Some("Astro Bot"));
        assert_eq!(juego_fijo_de("-"), None);
        assert_eq!(juego_fijo_de("Ninguno"), None);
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
