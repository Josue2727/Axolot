// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Extra: historial de sesiones de juego (con qué dispositivo, cuándo empezó y cuándo terminó),
//! para saber de qué consola es cada clip y elegir bien la portada de Inicio.
//!
//! «Recientes» guarda solo la última vez de cada dispositivo: con eso, los clips de sesiones
//! anteriores quedaban a nombre de otra consola (la portada de la Xbox salía de un clip de la
//! capturadora). Lo escriben la app (PS y Xbox) y el visor de la capturadora, que es otro
//! proceso: por eso es un archivo de líneas que solo se agregan (`I` al empezar y `F` al
//! terminar), en la carpeta de datos.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// Id de la capturadora en Inicio (el mismo que usa la app).
pub const ID_CAPTURA: &str = "captura";
/// Lo más que se cree que dura una sesión sin fin anotado (la app se cerró de golpe).
pub const SIN_FIN: i64 = 12 * 3600;
/// Un clip guardado poco después de terminar la sesión sigue siendo de ella.
pub const MARGEN: i64 = 120;
/// Cuántas líneas se guardan (al pasarse de la mitad más, quedan las más nuevas).
const MAXIMO: usize = 400;

/// Una sesión del historial.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sesion {
    pub id: String,
    pub inicio: i64,
    /// `None`: no se anotó el fin (sigue o la app se cerró de golpe).
    pub fin: Option<i64>,
}

/// Lo que dura una sesión para los clips: de `desde` a `hasta` (con el margen, y una sin fin
/// anotado acaba cuando empieza la siguiente o a las [`SIN_FIN`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tramo {
    pub id: String,
    pub desde: i64,
    pub hasta: i64,
}

fn ruta() -> PathBuf {
    crate::carpeta_datos().join("sesiones.txt")
}

/// Segundos desde 1970 (la hora de los clips).
pub fn ahora() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Lee el historial, del más viejo al más nuevo (lo que no se entiende se salta).
pub fn leer(texto: &str) -> Vec<Sesion> {
    let mut v: Vec<Sesion> = Vec::new();
    for l in texto.lines() {
        let partes: Vec<&str> = l.trim_end_matches('\r').split('\t').collect();
        match partes.as_slice() {
            ["I", inicio, id] if !id.is_empty() => {
                if let Ok(inicio) = inicio.parse() {
                    v.push(Sesion {
                        id: (*id).to_owned(),
                        inicio,
                        fin: None,
                    });
                }
            }
            ["F", inicio, fin, id] => {
                let (Ok(inicio), Ok(fin)) = (inicio.parse::<i64>(), fin.parse::<i64>()) else {
                    continue;
                };
                if let Some(s) = v
                    .iter_mut()
                    .rev()
                    .find(|s| s.inicio == inicio && s.id == *id)
                {
                    s.fin = Some(fin.max(inicio));
                }
            }
            _ => {}
        }
    }
    v
}

/// Los tramos de las sesiones, ordenados por inicio.
pub fn tramos(sesiones: &[Sesion]) -> Vec<Tramo> {
    let mut v: Vec<&Sesion> = sesiones.iter().collect();
    v.sort_by_key(|s| s.inicio);
    v.iter()
        .enumerate()
        .map(|(i, s)| {
            let hasta = match s.fin {
                Some(f) => f + MARGEN,
                None => {
                    let siguiente = v[i + 1..]
                        .iter()
                        .map(|o| o.inicio)
                        .find(|&o| o > s.inicio)
                        .unwrap_or(i64::MAX);
                    (s.inicio + SIN_FIN).min(siguiente)
                }
            };
            Tramo {
                id: s.id.clone(),
                desde: s.inicio,
                hasta,
            }
        })
        .collect()
}

/// De qué dispositivo es algo (un clip) de la hora `hora`: de la sesión que estaba en marcha o
/// acababa de terminar; si hay varias, la que empezó última. Fuera de toda sesión, de ninguno.
pub fn dueno(hora: i64, tramos: &[Tramo]) -> Option<&str> {
    tramos
        .iter()
        .filter(|t| t.desde <= hora && hora <= t.hasta)
        .max_by_key(|t| t.desde)
        .map(|t| t.id.as_str())
}

fn agregar(linea: &str) {
    let r = ruta();
    let hecho = (|| -> std::io::Result<()> {
        if let Some(c) = r.parent() {
            std::fs::create_dir_all(c)?;
        }
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&r)?;
        f.write_all(format!("{linea}\n").as_bytes())
    })();
    match hecho {
        Ok(()) => recortar(&r),
        Err(e) => tracing::warn!("sessions: could not save the session history: {e}"),
    }
}

/// Deja las [`MAXIMO`] líneas más nuevas cuando hay muchas más.
fn recortar(r: &Path) {
    let Ok(t) = std::fs::read_to_string(r) else {
        return;
    };
    let n = t.lines().count();
    if n <= MAXIMO + MAXIMO / 2 {
        return;
    }
    let resto: Vec<&str> = t.lines().skip(n - MAXIMO).collect();
    if let Err(e) = std::fs::write(r, resto.join("\n") + "\n") {
        tracing::debug!("sessions: could not trim the history: {e}");
    }
}

/// Anota que empezó una sesión con `id`. Devuelve su hora de inicio (para [`terminar`]).
pub fn empezar(id: &str) -> Option<i64> {
    if id.is_empty() || id.contains(['\t', '\n', '\r']) {
        return None;
    }
    let inicio = ahora();
    agregar(&format!("I\t{inicio}\t{id}"));
    Some(inicio)
}

/// Anota que terminó la sesión de `id` que empezó a la hora `inicio`.
pub fn terminar(id: &str, inicio: i64) {
    agregar(&format!("F\t{inicio}\t{}\t{id}", ahora()));
}

/// Los streams de la app (PS y Xbox): el que se eligió y todavía no se conecta, y el que está
/// conectado. Al conectar se para el anterior antes de empezar el nuevo, así que hacen falta
/// los dos para terminar el que de verdad se paró.
#[derive(Debug, Default)]
struct Streams {
    pendiente: Option<(String, i64)>,
    actual: Option<(String, i64)>,
}

impl Streams {
    /// Se eligió jugar con uno: queda pendiente hasta que se conecte.
    fn elegido(&mut self, id: &str, inicio: i64) {
        self.pendiente = Some((id.to_owned(), inicio));
    }

    /// Empieza la conexión (ya se paró el anterior): el pendiente pasa a ser el actual.
    /// Devuelve el que había, si quedó sin terminar (una conexión que falló), para cerrarlo.
    fn conectando(&mut self) -> Option<(String, i64)> {
        std::mem::replace(&mut self.actual, self.pendiente.take())
    }

    /// Se paró el stream: el que hay que terminar.
    fn parado(&mut self) -> Option<(String, i64)> {
        self.actual.take()
    }
}

static STREAMS: Mutex<Streams> = Mutex::new(Streams {
    pendiente: None,
    actual: None,
});

fn streams() -> std::sync::MutexGuard<'static, Streams> {
    STREAMS.lock().unwrap_or_else(|p| p.into_inner())
}

/// Se eligió jugar en la consola `id` (PS o Xbox): anota el inicio de su sesión.
pub fn empezar_stream(id: &str) {
    if let Some(inicio) = empezar(id) {
        streams().elegido(id, inicio);
    }
}

/// La app empieza a conectarse (después de parar el stream anterior).
pub fn stream_conectando() {
    let viejo = streams().conectando();
    if let Some((id, inicio)) = viejo {
        terminar(&id, inicio);
    }
}

/// Se paró el stream conectado: anota el fin de su sesión.
pub fn terminar_stream() {
    let parado = streams().parado();
    if let Some((id, inicio)) = parado {
        terminar(&id, inicio);
    }
}

/// El historial guardado.
pub fn lista() -> Vec<Sesion> {
    std::fs::read_to_string(ruta())
        .map(|t| leer(&t))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_inicios_y_fines() {
        let t = "I\t100\tps5:AA\nF\t100\t400\tps5:AA\nbasura\nI\t500\tcaptura\r\n\
                 F\t999\t1000\totra\nI\tx\txbox\nI\t600\t\n";
        assert_eq!(
            leer(t),
            vec![
                Sesion {
                    id: "ps5:AA".into(),
                    inicio: 100,
                    fin: Some(400)
                },
                Sesion {
                    id: "captura".into(),
                    inicio: 500,
                    fin: None
                },
            ]
        );
    }

    #[test]
    fn cada_clip_es_de_la_sesion_en_marcha() {
        let s = leer(
            "I\t1000\txbox\nF\t1000\t2000\txbox\nI\t3000\tcaptura\nI\t5000\tps5\n\
             F\t5000\t6000\tps5\n",
        );
        let t = tramos(&s);
        assert_eq!(dueno(999, &t), None, "antes de todo");
        assert_eq!(dueno(1500, &t), Some("xbox"));
        assert_eq!(dueno(2000 + MARGEN, &t), Some("xbox"), "guardado al cerrar");
        // Entre sesiones (lo que antes iba a la Xbox): de nadie.
        assert_eq!(dueno(2500, &t), None);
        // La capturadora sin fin anotado termina cuando empieza la PS5.
        assert_eq!(dueno(4000, &t), Some("captura"));
        assert_eq!(dueno(5500, &t), Some("ps5"));
        assert_eq!(dueno(6000 + MARGEN + 1, &t), None);
        // Una sin fin y sin otra después dura hasta SIN_FIN.
        let s = leer("I\t100\tcaptura\n");
        let t = tramos(&s);
        assert_eq!(dueno(100 + SIN_FIN, &t), Some("captura"));
        assert_eq!(dueno(101 + SIN_FIN, &t), None);
    }

    /// Cambiar de consola con un stream en marcha: se termina el viejo, no el que se eligió.
    #[test]
    fn se_termina_el_stream_que_se_paro() {
        let mut s = Streams::default();
        s.elegido("ps5", 100);
        assert_eq!(s.conectando(), None);
        // Con la PS5 conectada se elige la Xbox: `connect` para la PS5 y luego conecta.
        s.elegido("xbox", 200);
        assert_eq!(s.parado(), Some(("ps5".into(), 100)));
        assert_eq!(s.conectando(), None);
        assert_eq!(s.parado(), Some(("xbox".into(), 200)));
        assert_eq!(s.parado(), None, "una sola vez");
        // Una conexión que falló (sin stream que parar) se cierra al conectar la siguiente.
        s.elegido("ps4", 300);
        s.conectando();
        s.elegido("ps5", 400);
        assert_eq!(s.conectando(), Some(("ps4".into(), 300)));
        assert_eq!(s.parado(), Some(("ps5".into(), 400)));
    }

    #[test]
    fn ids_raros_no_se_anotan() {
        assert_eq!(empezar(""), None);
        assert_eq!(empezar("a\tb"), None);
        assert_eq!(empezar("a\nb"), None);
    }
}
