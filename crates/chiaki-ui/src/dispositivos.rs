//! Extra: todo lo que se puede jugar o ver desde Inicio, en una sola lista: las PlayStation
//! (en la red, agregadas a mano o de la cuenta de PSN), las Xbox de la cuenta (en pruebas) y la
//! capturadora HDMI si hay una conectada. Extra: si se eligió qué consola llega por la
//! capturadora (ver [`crate::capturadora::Fuente`]), se muestra con su nombre («PS3», «Xbox»…)
//! y su dibujo, con el mismo id y el mismo visor.
//!
//! Cada uno tiene un id estable: el de [`crate::pages::inicio::id_de`] para las PlayStation,
//! `xbox:<id>` para las Xbox y `captura` para la capturadora. El orden de la fila lo eligen
//! «Principal» (sale primero y en la portada) y `plus/inicio_orden` (ver Apariencia).

use chiaki_i18n::t;
use gpui::Context;

use crate::app::AppShell;
use crate::capturadora::Fuente;
use crate::components::StatusKind;
use crate::consola::TipoConsola;
use crate::lista_ini;
use crate::pages::home::ConsoleEntry;
use crate::recientes;

/// El id de la capturadora.
pub const ID_CAPTURA: &str = "captura";

/// Qué es.
#[derive(Clone, Debug)]
pub enum Clase {
    /// En una caja: es mucho más grande que las otras.
    Ps(Box<ConsoleEntry>),
    Xbox(chiaki_xbox::Consola),
    /// La capturadora conectada (su nombre) y qué llega por ella.
    Captura(String, Fuente),
}

/// Algo de la fila de Inicio.
#[derive(Clone, Debug)]
pub struct Dispositivo {
    pub id: String,
    pub clase: Clase,
}

/// Qué hace el botón grande.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Boton {
    Jugar,
    Encender,
    Vincular,
    AbrirVisor,
    /// Sin conexión: no hay nada que hacer todavía.
    NoDisponible,
}

impl Boton {
    pub fn texto(self) -> &'static str {
        match self {
            Boton::Jugar => t!("inicio.jugar"),
            Boton::Encender => t!("inicio.encender_y_jugar"),
            Boton::Vincular => t!("inicio.vincular"),
            Boton::AbrirVisor => t!("inicio.abrir_visor"),
            Boton::NoDisponible => t!("inicio.no_disponible"),
        }
    }
}

impl Dispositivo {
    pub fn nombre(&self) -> String {
        match &self.clase {
            Clase::Ps(e) => e.name.clone(),
            Clase::Xbox(c) => c.nombre.clone(),
            Clase::Captura(_, f) => f
                .nombre()
                .map_or_else(|| t!("inicio.capturadora").to_owned(), str::to_owned),
        }
    }

    /// Estado (para el color) y su texto.
    pub fn estado(&self) -> (StatusKind, &'static str) {
        match &self.clase {
            Clase::Ps(e) => (e.status, e.status_label),
            Clase::Xbox(c) if crate::pages::inicio_xbox::encendiendo(&c.id) => {
                (StatusKind::Standby, t!("home.xbox_waking"))
            }
            Clase::Xbox(c) => crate::pages::inicio_xbox::estado(c),
            Clase::Captura(..) => (StatusKind::Ready, t!("inicio.conectada")),
        }
    }

    pub fn listo(&self) -> bool {
        self.estado().0 == StatusKind::Ready
    }

    /// El dibujo que le toca (la capturadora sin consola elegida no tiene: usa su ícono; con
    /// una, el de esa consola).
    pub fn tipo(&self) -> Option<TipoConsola> {
        match &self.clase {
            Clase::Ps(e) => e.tipo(),
            Clase::Xbox(c) => Some(crate::pages::inicio_xbox::tipo(c)),
            Clase::Captura(_, f) => tipo_de_fuente(*f),
        }
    }

    /// El modelo para la insignia («PS5», «Xbox Series X», «HDMI»; una consola por la
    /// capturadora, «Capturadora»).
    pub fn modelo(&self) -> Option<String> {
        match &self.clase {
            Clase::Ps(e) => e.tipo().map(|t| t.nombre().to_owned()),
            Clase::Xbox(c) => Some(c.modelo().to_owned()),
            Clase::Captura(_, f) if f.nombre().is_some() => {
                Some(t!("ajustes.capturadora").to_owned())
            }
            Clase::Captura(..) => Some("HDMI".to_owned()),
        }
    }

    /// La línea grande de la portada: qué está pasando.
    pub fn linea(&self) -> String {
        match &self.clase {
            Clase::Ps(e) => match (&e.running_app, e.status) {
                (Some(app), _) => t!("inicio.jugando_ahora", juego = app),
                (None, StatusKind::Ready) => t!("inicio.linea_lista").to_owned(),
                (None, StatusKind::Standby) => t!("inicio.linea_reposo").to_owned(),
                (None, StatusKind::Unregistered) => t!("inicio.linea_sin_vincular").to_owned(),
                (None, StatusKind::Offline) => t!("inicio.linea_sin_conexion").to_owned(),
            },
            Clase::Xbox(_) => t!("inicio.linea_xbox").to_owned(),
            Clase::Captura(_, Fuente::Ps3) => t!("ps3.linea").to_owned(),
            Clase::Captura(..) => t!("inicio.linea_captura").to_owned(),
        }
    }

    /// La línea chica: dónde está (respeta el modo streamer).
    pub fn detalle(&self, modo_streamer: bool) -> String {
        match &self.clase {
            Clase::Ps(e) if e.psn => t!("inicio.detalle_psn").to_owned(),
            Clase::Ps(e) => crate::plus::direccion_visible(modo_streamer, &e.addr),
            Clase::Xbox(c) if c.wifi => {
                format!("{} · {}", c.modelo(), t!("settings.extras.xbox_wifi"))
            }
            Clase::Xbox(c) => c.modelo().to_owned(),
            Clase::Captura(nombre, _) => nombre.clone(),
        }
    }

    pub fn boton(&self) -> Boton {
        match &self.clase {
            Clase::Ps(e) => match e.status {
                StatusKind::Ready => Boton::Jugar,
                StatusKind::Standby if e.registered.is_some() => Boton::Encender,
                StatusKind::Standby => Boton::Vincular,
                StatusKind::Unregistered => Boton::Vincular,
                StatusKind::Offline => Boton::NoDisponible,
            },
            Clase::Xbox(c) => match crate::pages::inicio_xbox::estado(c).0 {
                // Apagada: se enciende por internet y se abre cuando está lista.
                StatusKind::Offline => Boton::Encender,
                _ => Boton::Jugar,
            },
            Clase::Captura(..) => Boton::AbrirVisor,
        }
    }

    /// Para «Recientes» de la barra lateral.
    pub fn clase_reciente(&self) -> recientes::Clase {
        match &self.clase {
            Clase::Ps(e) if e.ps5 => recientes::Clase::Ps5,
            Clase::Ps(_) => recientes::Clase::Ps4,
            Clase::Xbox(_) => recientes::Clase::Xbox,
            Clase::Captura(_, Fuente::Ps3) => recientes::Clase::Ps3,
            Clase::Captura(..) => recientes::Clase::Captura,
        }
    }

    /// Hace lo del botón grande.
    pub fn usar(&self, shell: &mut AppShell, cx: &mut Context<AppShell>) {
        match (&self.clase, self.boton()) {
            (Clase::Ps(e), Boton::Encender) => crate::pages::inicio::encender_y_jugar(shell, e, cx),
            (Clase::Ps(e), Boton::Vincular) => crate::pages::agregar::vincular(shell, e, cx),
            // Sin conexión, igual se intenta: la PS avisa qué falta.
            (Clase::Ps(e), _) => crate::pages::home::connect_entry(shell, e, cx),
            (Clase::Xbox(c), _) => {
                if self.boton() != Boton::NoDisponible {
                    recientes::recordar(
                        shell.backend.settings(),
                        &self.id,
                        &c.nombre,
                        self.clase_reciente(),
                    );
                }
                crate::pages::inicio_xbox::jugar(shell, c, cx);
            }
            (Clase::Captura(..), _) => {
                recientes::recordar(
                    shell.backend.settings(),
                    ID_CAPTURA,
                    &self.nombre(),
                    self.clase_reciente(),
                );
                crate::capturadora::abrir(shell, cx);
            }
        }
    }

    /// Las opciones (△ o el botón «⋯»): el menú de la consola; la capturadora y las Xbox no
    /// tienen, así que llevan a sus ajustes.
    pub fn opciones(&self, shell: &mut AppShell, cx: &mut Context<AppShell>) {
        match &self.clase {
            Clase::Ps(e) => crate::pages::home::open_host_menu(shell, e, cx),
            Clase::Xbox(_) | Clase::Captura(..) => shell.navigate(crate::app::Route::Settings, cx),
        }
    }
}

/// El dibujo de la consola que llega por la capturadora (la Switch y las que no se saben no
/// tienen: se ve el ícono de la capturadora). De las Xbox no se sabe el modelo: la Series.
fn tipo_de_fuente(f: Fuente) -> Option<TipoConsola> {
    match f {
        Fuente::Ps5 => Some(TipoConsola::Ps5),
        Fuente::Ps4 => Some(TipoConsola::Ps4),
        Fuente::Ps3 => Some(TipoConsola::Ps3),
        Fuente::Xbox => Some(TipoConsola::XboxSeries),
        Fuente::Switch | Fuente::Otra | Fuente::Desconocida => None,
    }
}

/// Todo lo de Inicio, en el orden elegido (lo principal primero).
pub fn todos(shell: &AppShell, cx: &mut Context<AppShell>) -> Vec<Dispositivo> {
    // Extra: el perfil de invitado es «solo capturadora».
    let mut lista: Vec<Dispositivo> = if es_invitado(shell) {
        Vec::new()
    } else {
        crate::pages::home::console_entries(shell)
            .into_iter()
            .map(|e| Dispositivo {
                id: crate::pages::inicio::id_de(&e),
                clase: Clase::Ps(Box::new(e)),
            })
            .collect()
    };
    lista.extend(otros(shell, cx));
    let (orden, principal) = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        (
            leer_orden(&s.plus_inicio_orden()),
            s.plus_inicio_principal(),
        )
    };
    let ids: Vec<&str> = lista.iter().map(|d| d.id.as_str()).collect();
    let indices = ordenar(&ids, &orden, &principal);
    let mut huecos: Vec<Option<Dispositivo>> = lista.into_iter().map(Some).collect();
    indices
        .into_iter()
        .filter_map(|i| huecos[i].take())
        .collect()
}

/// Extra: lo que no es una PlayStation de Remote Play: las Xbox de la cuenta y la capturadora
/// (con la consola que llega por ella). Al invitado, solo la capturadora. Lo usan Inicio y la
/// página Consolas.
pub fn otros(shell: &AppShell, cx: &mut Context<AppShell>) -> Vec<Dispositivo> {
    let mut lista: Vec<Dispositivo> = Vec::new();
    if !es_invitado(shell) {
        lista.extend(
            crate::pages::inicio_xbox::consolas(cx)
                .into_iter()
                .map(|c| Dispositivo {
                    id: format!("xbox:{}", c.id),
                    clase: Clase::Xbox(c),
                }),
        );
    }
    let (preferida, consolas) = {
        let s = shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        (s.plus_captura_dispositivo(), s.plus_captura_consolas())
    };
    if let Some(nombre) = crate::capturadora::conectada(&preferida, cx) {
        let fuente = crate::capturadora::fuente_de(&consolas, &nombre);
        lista.push(Dispositivo {
            id: ID_CAPTURA.to_owned(),
            clase: Clase::Captura(nombre, fuente),
        });
    }
    lista
}

fn es_invitado(shell: &AppShell) -> bool {
    crate::perfiles::es_invitado(
        &shell
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|p| p.into_inner()),
    )
}

/// El orden guardado (ids).
pub fn leer_orden(texto: &str) -> Vec<String> {
    lista_ini::leer(texto)
        .into_iter()
        .filter_map(|c| c.into_iter().next())
        .collect()
}

/// El orden listo para guardar (lo usa Ajustes › Apariencia).
pub fn escribir_orden(ids: &[String]) -> String {
    lista_ini::escribir(ids.iter().map(|id| [id.as_str()]))
}

/// Los índices de `ids` en el orden de Inicio: primero el principal, después los que están en
/// `orden` (en ese orden) y al final el resto, como venían.
pub fn ordenar(ids: &[&str], orden: &[String], principal: &str) -> Vec<usize> {
    let posicion = |id: &str| {
        if !principal.is_empty() && id == principal {
            (0, 0)
        } else {
            match orden.iter().position(|o| o == id) {
                Some(p) => (1, p),
                None => (2, 0),
            }
        }
    };
    let mut indices: Vec<usize> = (0..ids.len()).collect();
    // `sort_by_key` es estable: los que no están en el orden quedan como venían.
    indices.sort_by_key(|&i| posicion(ids[i]));
    indices
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_principal_primero_y_despues_el_orden() {
        let ids = ["a", "b", "c", "d", "e"];
        let orden = vec!["d".to_owned(), "b".to_owned(), "zz".to_owned()];
        assert_eq!(ordenar(&ids, &orden, ""), [3, 1, 0, 2, 4]);
        assert_eq!(ordenar(&ids, &orden, "e"), [4, 3, 1, 0, 2]);
        assert_eq!(ordenar(&ids, &orden, "b"), [1, 3, 0, 2, 4]);
        // Un principal que ya no está no cambia nada.
        assert_eq!(ordenar(&ids, &[], "x"), [0, 1, 2, 3, 4]);
    }

    #[test]
    fn orden_ida_y_vuelta() {
        let ids = vec![
            "a1b2".to_owned(),
            "xbox:F4 00".to_owned(),
            ID_CAPTURA.to_owned(),
        ];
        let texto = escribir_orden(&ids);
        assert!(!texto.contains(' '));
        assert_eq!(leer_orden(&texto), ids);
        assert!(leer_orden("").is_empty());
    }

    fn captura(f: Fuente) -> Dispositivo {
        Dispositivo {
            id: ID_CAPTURA.to_owned(),
            clase: Clase::Captura("USB3.0 Capture".to_owned(), f),
        }
    }

    /// Sin consola elegida, la capturadora se ve como siempre; con una, con su nombre y su
    /// dibujo, pero el mismo id y el mismo botón (abrir el visor, sin despertar ni vincular).
    #[test]
    fn la_capturadora_con_su_consola() {
        let antes = captura(Fuente::Desconocida);
        assert_eq!(antes.nombre(), t!("inicio.capturadora"));
        assert_eq!(antes.tipo(), None);
        assert_eq!(antes.modelo().as_deref(), Some("HDMI"));
        for (f, nombre, tipo) in [
            (Fuente::Ps5, "PS5", Some(TipoConsola::Ps5)),
            (Fuente::Ps3, "PS3", Some(TipoConsola::Ps3)),
            (Fuente::Xbox, "Xbox", Some(TipoConsola::XboxSeries)),
            (Fuente::Switch, "Switch", None),
        ] {
            let d = captura(f);
            assert_eq!(d.nombre(), nombre);
            assert_eq!(d.tipo(), tipo);
            assert_eq!(d.modelo().as_deref(), Some(t!("ajustes.capturadora")));
            assert_eq!(d.boton(), Boton::AbrirVisor);
            assert!(d.listo());
        }
        assert_eq!(captura(Fuente::Otra).nombre(), t!("inicio.capturadora"));
        assert_eq!(captura(Fuente::Ps3).clase_reciente(), recientes::Clase::Ps3);
        assert_eq!(captura(Fuente::Ps5).clase_reciente(), recientes::Clase::Captura);
    }
}
