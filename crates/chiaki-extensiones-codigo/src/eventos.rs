//! Los eventos que la app les cuenta a las extensiones (los del WIT, `tipos.evento`), sin tipos de
//! wasmtime para que la app los pueda armar desde cualquier parte.
//!
//! Solo llevan lo que dice el WIT: tipo y nombre visible de la consola, el juego, duraciones y el
//! nombre de un clip (sin su carpeta). Nunca direcciones, claves, cuentas ni contenido.

use chiaki_extensiones::manifiesto::caracter_raro;
use chiaki_extensiones::Capacidad;

/// Largo máximo del nombre de una consola.
pub const MAX_NOMBRE: usize = 100;
/// Largo máximo del nombre de un juego.
pub const MAX_JUEGO: usize = 200;
/// Largo máximo del nombre de un clip.
pub const MAX_ARCHIVO: usize = 255;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Consola {
    Ps5,
    Ps4,
    Xbox,
    Capturadora,
    Otra,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoConsola {
    Encendida,
    Reposo,
    Apagada,
    Desconocido,
}

/// Una sesión de juego.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sesion {
    pub consola: Consola,
    /// El nombre visible de la consola.
    pub nombre: String,
    pub juego: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Evento {
    SesionIniciada(Sesion),
    SesionTerminada { sesion: Sesion, segundos: u32 },
    Consola { consola: Consola, nombre: String, estado: EstadoConsola },
    ClipGuardado { archivo: String, segundos: u32, juego: Option<String> },
    GrabacionIniciada,
    GrabacionDetenida { segundos: u32 },
}

/// Hasta `max` caracteres, sin caracteres de control ni de los que cambian la dirección del
/// texto (ver [`caracter_raro`]) y sin espacios a los lados.
pub(crate) fn cortar(s: &str, max: usize) -> String {
    let r: String = s
        .trim()
        .chars()
        .take(max)
        .map(|c| if caracter_raro(c) { ' ' } else { c })
        .collect();
    match r.trim() {
        t if t.len() == r.len() => r,
        t => t.to_owned(),
    }
}

fn juego(j: Option<String>) -> Option<String> {
    j.map(|j| cortar(&j, MAX_JUEGO)).filter(|j| !j.is_empty())
}

impl Sesion {
    fn limpia(self) -> Sesion {
        Sesion {
            consola: self.consola,
            nombre: cortar(&self.nombre, MAX_NOMBRE),
            juego: juego(self.juego),
        }
    }
}

impl Evento {
    /// La capacidad que hay que tener para recibirlo.
    pub fn capacidad(&self) -> Capacidad {
        match self {
            Evento::SesionIniciada(_) | Evento::SesionTerminada { .. } => Capacidad::EventosSesion,
            Evento::Consola { .. } => Capacidad::EventosConsola,
            Evento::ClipGuardado { .. }
            | Evento::GrabacionIniciada
            | Evento::GrabacionDetenida { .. } => Capacidad::EventosGrabacion,
        }
    }

    /// Con los textos cortados y el clip sin su carpeta.
    pub(crate) fn limpio(self) -> Evento {
        match self {
            Evento::SesionIniciada(s) => Evento::SesionIniciada(s.limpia()),
            Evento::SesionTerminada { sesion, segundos } => {
                Evento::SesionTerminada { sesion: sesion.limpia(), segundos }
            }
            Evento::Consola { consola, nombre, estado } => {
                Evento::Consola { consola, nombre: cortar(&nombre, MAX_NOMBRE), estado }
            }
            Evento::ClipGuardado { archivo, segundos, juego: j } => {
                let solo_nombre = archivo.rsplit(['/', '\\']).next().unwrap_or_default();
                Evento::ClipGuardado {
                    archivo: cortar(solo_nombre, MAX_ARCHIVO),
                    segundos,
                    juego: juego(j),
                }
            }
            e @ (Evento::GrabacionIniciada | Evento::GrabacionDetenida { .. }) => e,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn el_clip_va_sin_su_carpeta() {
        let e = Evento::ClipGuardado {
            archivo: r"C:\Users\alguien\Videos\Axolot\GTA VI 2026-11-29.mp4".into(),
            segundos: 30,
            juego: Some("  GTA VI\n".into()),
        }
        .limpio();
        assert_eq!(
            e,
            Evento::ClipGuardado {
                archivo: "GTA VI 2026-11-29.mp4".into(),
                segundos: 30,
                juego: Some("GTA VI".into())
            }
        );
        let e = Evento::ClipGuardado { archivo: "/home/x/clip.mkv".into(), segundos: 1, juego: Some(" ".into()) };
        assert!(matches!(e.limpio(), Evento::ClipGuardado { archivo, juego: None, .. } if archivo == "clip.mkv"));
    }

    fn sesion() -> impl Strategy<Value = Sesion> {
        (any::<String>(), proptest::option::of(any::<String>())).prop_map(|(nombre, juego)| Sesion {
            consola: Consola::Ps5,
            nombre,
            juego,
        })
    }

    proptest! {
        /// Cualquier texto: lo que llega a la extensión respeta los largos y no trae controles.
        #[test]
        fn textos_al_azar(s in sesion(), archivo in any::<String>(), segundos in any::<u32>()) {
            let eventos = [
                Evento::SesionIniciada(s.clone()),
                Evento::SesionTerminada { sesion: s.clone(), segundos },
                Evento::Consola { consola: Consola::Xbox, nombre: s.nombre.clone(), estado: EstadoConsola::Reposo },
                Evento::ClipGuardado { archivo, segundos, juego: s.juego.clone() },
            ];
            for e in eventos {
                let textos: Vec<String> = match e.limpio() {
                    Evento::SesionIniciada(s) | Evento::SesionTerminada { sesion: s, .. } => {
                        prop_assert!(s.nombre.chars().count() <= MAX_NOMBRE);
                        vec![s.nombre].into_iter().chain(s.juego).collect()
                    }
                    Evento::Consola { nombre, .. } => {
                        prop_assert!(nombre.chars().count() <= MAX_NOMBRE);
                        vec![nombre]
                    }
                    Evento::ClipGuardado { archivo, juego, .. } => {
                        prop_assert!(archivo.chars().count() <= MAX_ARCHIVO);
                        prop_assert!(!archivo.contains(['/', '\\']));
                        vec![archivo].into_iter().chain(juego).collect()
                    }
                    _ => vec![],
                };
                for t in textos {
                    prop_assert!(!t.chars().any(char::is_control));
                }
            }
        }
    }
}
