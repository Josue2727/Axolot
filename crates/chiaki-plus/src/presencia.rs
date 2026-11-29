// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Discord Rich Presence durante el stream. Como GTA-VI-RPC, pero para cualquier juego: se
//! pregunta a la consola qué corre (cada 20 s), se busca ese juego en el catálogo público
//! de Discord y se publica con su ID oficial → Discord muestra «Jugando a <juego>» con su
//! icono. Si Discord no conoce el juego (o estás en el menú) se usa el ID propio de
//! Ajustes › Extras, si lo hay; si no, no se muestra nada.
//!
//! La PS5 con firmware reciente ya no dice qué juego corre: entonces se muestra el juego fijo
//! de Ajustes (por defecto Grand Theft Auto VI), como hace GTA-VI-RPC con PS-WRAP.
//!
//! Extra: con otra consola por la capturadora (PS3, Xbox, Switch…, o una que no se sabe) no se
//! le pregunta nada a nadie: se nombra la consola (si se sabe) y se usa el juego fijo.

use std::net::IpAddr;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, SystemTime};

use crate::catalogo::{Catalogo, Entrada};
use crate::consola::{self, Juego};
use crate::discord::{Actividad, Cliente};

/// Extra: qué consola se juega.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Consola {
    /// Una PS5 (`true`) o una PS4: se le pregunta qué juego corre.
    Ps(bool),
    /// Otra que llega por la capturadora («PS3», «Xbox»…; `None` si no se sabe cuál).
    Otra(Option<String>),
}

enum Orden {
    Inicio {
        ip: Option<IpAddr>,
        consola: Consola,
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
    consola: &Consola,
    modo: &str,
    inicio: u64,
) -> Option<(String, Actividad)> {
    // El nombre largo y el corto; de otra consola, el mismo (y ninguno si no se sabe cuál).
    let (largo, corto) = match consola {
        Consola::Ps(true) => (Some("PlayStation 5"), Some("PS5")),
        Consola::Ps(false) => (Some("PlayStation 4"), Some("PS4")),
        Consola::Otra(n) => (n.as_deref(), n.as_deref()),
    };
    if let Some(e) = oficial {
        // Discord ya pone «Jugando a <juego>» con el nombre de la aplicación.
        return Some((
            e.id.clone(),
            Actividad {
                detalles: frase(&e.nombre).map_or_else(
                    || largo.map_or_else(|| modo.to_owned(), |l| format!("En {l}")),
                    str::to_owned,
                ),
                estado: corto.map_or_else(|| modo.to_owned(), |c| format!("{c} · {modo}")),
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
    let es_ps = matches!(consola, Consola::Ps(_));
    Some((
        id.to_owned(),
        Actividad {
            detalles: juego.map_or_else(
                || match largo {
                    Some(l) if es_ps => format!("En el menú de la {l}"),
                    Some(l) => format!("En {l}"),
                    None => modo.to_owned(),
                },
                |j| j.titulo.clone(),
            ),
            estado: modo.to_owned(),
            inicio,
            // La imagen de la aplicación propia es la de la PS5: con otra consola, ninguna.
            imagen: es_ps.then(|| "ps5".into()),
            texto_imagen: largo.map(str::to_owned),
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
                let mut sesion: Option<(Option<IpAddr>, Consola, String, u64)> = None;
                let mut mostrado: Option<(String, Actividad)> = None;
                let mut aviso_dado = false;
                let mut ultimo_juego: Option<String> = None;
                loop {
                    match rx.recv_timeout(SONDEO) {
                        Ok(Orden::Inicio { ip, consola, modo }) => {
                            let ahora = SystemTime::now()
                                .duration_since(SystemTime::UNIX_EPOCH)
                                .map_or(0, |d| d.as_secs());
                            sesion = Some((ip, consola, modo, ahora));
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
                    let Some((ip, cual, modo, inicio)) = &mut sesion else {
                        continue;
                    };
                    // Extra: solo a una PS5 o PS4 se le pregunta qué corre.
                    let de_consola = match cual {
                        Consola::Ps(ps5) => {
                            // Sin IP (capturadora): se busca la consola en la red.
                            if ip.is_none() {
                                *ip = consola::buscar(*ps5);
                            }
                            ip.and_then(|ip| consola::juego_en_curso(ip, *ps5))
                        }
                        Consola::Otra(_) => None,
                    };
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
                        cual,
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
        let _ = self.tx.send(Orden::Inicio {
            ip,
            consola: Consola::Ps(ps5),
            modo,
        });
    }

    /// Extra: por la capturadora llega otra consola (`nombre`, o `None` si no se sabe cuál): no
    /// se busca nada en la red.
    pub fn sesion_otra_consola(&self, nombre: Option<String>, modo: String) {
        let _ = self.tx.send(Orden::Inicio {
            ip: None,
            consola: Consola::Otra(nombre),
            modo,
        });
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
        let ps5 = Consola::Ps(true);
        let (app, a) = plan(Some(&j), Some(&gta()), Some("999"), &ps5, "Remote Play", 5).unwrap();
        assert_eq!(app, "1445160676522856458");
        // Como GTA-VI-RPC.
        assert_eq!(a.detalles, "Explorando Vice City");
        assert_eq!(a.estado, "PS5 · Remote Play");
        let otro = Entrada {
            id: "1".into(),
            nombre: "Astro Bot".into(),
            icono: None,
        };
        let (_, a2) = plan(None, Some(&otro), None, &Consola::Ps(false), "Capturadora", 5).unwrap();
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
        let ps5 = Consola::Ps(true);
        let (app, a) = plan(Some(&j), None, Some("123"), &ps5, "Capturadora HDMI", 5).unwrap();
        assert_eq!(app, "123");
        assert_eq!(a.detalles, "Juego Raro");
        assert_eq!(a.imagen.as_deref(), Some("ps5"));
        let (_, menu) = plan(None, None, Some("123"), &ps5, "x", 5).unwrap();
        assert_eq!(menu.detalles, "En el menú de la PlayStation 5");
        assert!(plan(Some(&j), None, None, &ps5, "x", 5).is_none());
        assert!(plan(None, None, Some("no-numerico"), &ps5, "x", 5).is_none());
    }

    /// Extra: otra consola por la capturadora se nombra tal cual, sin la imagen de la PS5; si
    /// no se sabe cuál es, no se nombra ninguna.
    #[test]
    fn otra_consola_sin_ps5() {
        let xbox = Consola::Otra(Some("Xbox".into()));
        let (_, a) = plan(None, Some(&gta()), None, &xbox, "Capturadora", 5).unwrap();
        assert_eq!(a.estado, "Xbox · Capturadora");
        let (_, menu) = plan(None, None, Some("123"), &xbox, "Capturadora", 5).unwrap();
        assert_eq!(menu.detalles, "En Xbox");
        assert_eq!(menu.imagen, None);
        assert_eq!(menu.texto_imagen.as_deref(), Some("Xbox"));
        let no_se = Consola::Otra(None);
        let (_, a) = plan(None, Some(&gta()), None, &no_se, "Capturadora", 5).unwrap();
        assert_eq!(a.estado, "Capturadora");
        let (_, menu) = plan(None, None, Some("123"), &no_se, "Capturadora", 5).unwrap();
        assert_eq!(menu.detalles, "Capturadora");
        assert_eq!(menu.texto_imagen, None);
        for a in [a, menu] {
            assert!(!format!("{a:?}").contains("PS5") && !format!("{a:?}").contains("PlayStation"));
        }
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
