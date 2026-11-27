// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Puntuación de cada segundo y de cada ventana de ~30 s, y elección de candidatos.
//!
//! Por segundo:
//! - **Micrófono**: el pico del segundo sobre tu nivel habitual (percentil 80 de los 5 min de
//!   alrededor). Un grito o una risa queda muy por encima de cuando hablas normal.
//! - **Voces de Discord**: igual, si la pista tiene sonido.
//! - **Juego**: un pico brusco sobre los segundos anteriores (choque, explosión, disparos).
//! - **Imagen**: cortes de escena de los fotogramas clave. Los segundos en negro o con la
//!   imagen quieta (menús, pausa, cargas) no cuentan y penalizan la ventana.
//! - **Marcas**: `Clip (F9)` (lo pediste tú) pesa mucho más que `Reacción`.

use std::path::PathBuf;

use super::senales::{Nivel, Senales};
use crate::marcas::Origen;

/// Duración de la ventana y dónde cae el pico dentro de ella (antes del pico va el contexto).
pub const ANTES: f64 = 18.0;
pub const DESPUES: f64 = 12.0;
/// Separación mínima entre candidatos de la misma partida.
pub const SEPARACION: f64 = 40.0;

/// Una grabación con sus señales.
#[derive(Debug, Clone)]
pub struct Partida {
    pub video: PathBuf,
    pub senales: Senales,
    /// Marcas de `<grabación> marcas.txt`, en segundos.
    pub marcas: Vec<(f64, Origen)>,
    /// Clips ya guardados `(nombre, inicio, fin)`.
    pub clips: Vec<(String, f64, f64)>,
}

impl Partida {
    pub fn nombre(&self) -> String {
        super::nombre_de(&self.video)
    }
}

/// Lo que aporta cada señal en un segundo.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Evento {
    /// Hablas en este segundo (0,3).
    pub micro: f32,
    /// Más fuerte que tu voz normal (grito, risa fuerte): hasta 1,5.
    pub intensidad: f32,
    /// dB del micro sobre tu voz normal (para explicar el motivo).
    pub micro_db: f32,
    /// Empiezas a hablar tras ≥15 s callado: lo típico de una reacción.
    pub arranque: f32,
    pub voces: f32,
    /// Golpe brusco del juego (choque, explosión, disparo).
    pub juego: f32,
    pub juego_db: f32,
    /// Juego sostenido por encima de lo normal (persecución, tiroteo).
    pub accion: f32,
    pub corte: f32,
    pub muerto: bool,
}

/// Percentil `p` (0–1) de `v` (lo desordena).
pub fn percentil(v: &mut [f32], p: f32) -> f32 {
    if v.is_empty() {
        return super::senales::SILENCIO_DB;
    }
    let k = ((v.len() - 1) as f32 * p).round() as usize;
    *v.select_nth_unstable_by(k, f32::total_cmp).1
}

/// Nivel habitual: percentil `p` de `f(nivel)` en ±`radio` segundos, calculado cada 10 s.
pub fn nivel_habitual(n: &[Nivel], radio: usize, p: f32, f: impl Fn(&Nivel) -> f32) -> Vec<f32> {
    let mut base = vec![super::senales::SILENCIO_DB; n.len()];
    let mut tmp = Vec::with_capacity(2 * radio + 1);
    let mut i = 0;
    while i < n.len() {
        let (a, b) = (i.saturating_sub(radio), (i + radio + 1).min(n.len()));
        tmp.clear();
        tmp.extend(n[a..b].iter().map(&f));
        let v = percentil(&mut tmp, p);
        for x in base.iter_mut().skip(i).take(10) {
            *x = v;
        }
        i += 10;
    }
    base
}

/// ¿La pista tiene algo de sonido? (percentil 99 del pico por encima de −60 dB).
pub fn tiene_sonido(n: &[Nivel]) -> bool {
    let mut v: Vec<f32> = n.iter().map(|x| x.pico).collect();
    percentil(&mut v, 0.99) > -60.0
}

/// Umbral de «hay voz» en el pico de un segundo.
pub const VOZ_DB: f32 = -32.0;

/// Por debajo de esta energía (dBFS) el juego está apagado: con el mapa o la pausa abiertos
/// GTA VI baja el sonido a unos −54 dB; jugando ronda −20 a −30.
pub const JUEGO_APAGADO_DB: f32 = -45.0;

/// Tu voz normal en esta grabación: la mediana del pico de los segundos con voz. Con el
/// limitador del micro los gritos apenas suben unos dB sobre esto.
pub fn voz_normal(n: &[Nivel]) -> f32 {
    let mut v: Vec<f32> = n.iter().map(|x| x.pico).filter(|&p| p > VOZ_DB).collect();
    if v.len() < 20 {
        return -18.0;
    }
    percentil(&mut v, 0.5)
}

/// Puntos de una voz: (habla, intensidad, dB sobre la voz normal).
fn voz(pico: f32, normal: f32) -> (f32, f32, f32) {
    let sobre = pico - normal;
    if pico <= VOZ_DB {
        return (0.0, 0.0, sobre);
    }
    (0.3, ((sobre - 2.0) / 6.0).clamp(0.0, 1.5), sobre)
}

pub fn eventos(s: &Senales) -> Vec<Evento> {
    let n = s.segundos();
    // Lo que el micrófono oye del juego por los parlantes no eres tú hablando.
    let propio: Vec<Nivel> = (0..s.micro.len())
        .filter(|&i| !s.es_eco(i))
        .map(|i| s.micro[i])
        .collect();
    let normal_m = voz_normal(&propio);
    let normal_v = voz_normal(&s.voces);
    let con_voces = tiene_sonido(&s.voces);
    let base_j = nivel_habitual(&s.juego, 150, 0.5, |x| x.rms);
    // Tras un rato largo en el mapa o en pausa, el nivel habitual baja al del menú; no se
    // deja que baje de lo normal jugando menos 6 dB.
    let mut sonando: Vec<f32> = s
        .juego
        .iter()
        .map(|x| x.rms)
        .filter(|&r| r > JUEGO_APAGADO_DB)
        .collect();
    let suelo_j = if sonando.is_empty() {
        JUEGO_APAGADO_DB
    } else {
        percentil(&mut sonando, 0.5) - 6.0
    };
    let muertos: Vec<bool> = (0..n).map(|i| s.imagen_muerta(i)).collect();
    let hablando: Vec<bool> = (0..n)
        .map(|i| !s.es_eco(i) && s.micro.get(i).is_some_and(|m| m.pico > VOZ_DB))
        .collect();
    let mut v = Vec::with_capacity(n);
    for i in 0..n {
        let mut e = Evento {
            muerto: muertos[i],
            ..Evento::default()
        };
        if let Some(m) = s.micro.get(i).filter(|_| !s.es_eco(i)) {
            (e.micro, e.intensidad, e.micro_db) = voz(m.pico, normal_m);
        }
        let antes_callado = hablando[i.saturating_sub(15)..i]
            .iter()
            .filter(|&&h| h)
            .count()
            <= 1;
        if hablando[i] && antes_callado {
            e.arranque = 1.0;
        }
        if con_voces {
            if let Some(m) = s.voces.get(i) {
                let (habla, intensidad, _) = voz(m.pico, normal_v);
                e.voces = habla + intensidad;
            }
        }
        // Golpe: pico de este segundo contra la energía de los 8 anteriores. Si el juego venía
        // apagado (mapa, pausa o carga), el sonido que vuelve al cerrarlos no cuenta.
        let desde = i.saturating_sub(8);
        let previos = &s.juego[desde..i];
        if !previos.is_empty() && !muertos[desde..i].iter().any(|&m| m) {
            let mut r: Vec<f32> = previos.iter().map(|x| x.rms).collect();
            let antes = percentil(&mut r, 0.5);
            let j = s.juego[i].pico;
            if antes > JUEGO_APAGADO_DB {
                e.juego_db = j - antes;
                if j > -30.0 {
                    e.juego = ((e.juego_db - 10.0) / 12.0).clamp(0.0, 1.0);
                }
            }
        }
        e.accion = ((s.juego[i].rms - base_j[i].max(suelo_j) - 6.0) / 10.0).clamp(0.0, 1.0);
        e.corte = ((s.corte_max(i as f32, i as f32 + 1.0) - 15.0) / 40.0).clamp(0.0, 0.5);
        v.push(e);
    }
    v
}

/// Puntos extra por segundo de las marcas: F9 cubre los 30 s del búfer (la marca cae a la
/// mitad); una reacción se guarda ~10 s después de la marca.
pub fn bonus_marcas(marcas: &[(f64, Origen)], n: usize) -> Vec<f32> {
    let mut b = vec![0.0f32; n];
    for &(t, o) in marcas {
        let (a, z, valor) = match o {
            Origen::Manual => (t - 15.0, t + 15.0, 0.25),
            Origen::Reaccion => (t, t + 15.0, 0.08),
        };
        let (a, z) = (a.max(0.0) as usize, (z.max(0.0) as usize).min(n));
        for x in b.iter_mut().take(z).skip(a) {
            *x += valor;
        }
    }
    b
}

/// Un momento propuesto.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Candidato {
    /// Índice en la lista de partidas.
    pub partida: usize,
    /// Segundo del pico (la reacción o el golpe).
    pub pico: f64,
    pub inicio: f64,
    pub fin: f64,
    /// Suma de la ventana (señales + marcas).
    pub suma: f64,
    /// Puntos extra de la transcripción.
    pub extra: f64,
    pub motivos: Vec<String>,
    /// Clip que ya existía para este momento.
    pub clip: Option<String>,
    pub texto_micro: String,
    pub texto_voces: String,
    pub palabras: Vec<String>,
    pub hoja: Option<PathBuf>,
}

impl Candidato {
    /// 0–100.
    pub fn puntuacion(&self) -> u32 {
        let x = self.suma + self.extra;
        (100.0 * (1.0 - (-x / 8.0).exp())).round() as u32
    }
}

/// Sumas acumuladas (para sumar cualquier tramo en O(1)).
fn acumulada(v: impl Iterator<Item = f64>) -> Vec<f64> {
    let mut a = vec![0.0];
    for x in v {
        a.push(a[a.len() - 1] + x);
    }
    a
}

/// Puntos de cada ventana `[c − ANTES, c + DESPUES)`: cada señal con su tope (una charla
/// larga no debe tapar un grito corto), más las marcas, y penalizada por la imagen muerta.
pub fn ventanas(ev: &[Evento], bonus: &[f32]) -> Vec<f64> {
    let n = ev.len();
    let vivo = |e: &Evento, x: f32| if e.muerto { 0.0 } else { f64::from(x) };
    let m = acumulada(ev.iter().map(|e| vivo(e, e.micro)));
    let k = acumulada(ev.iter().map(|e| vivo(e, e.intensidad)));
    let a = acumulada(ev.iter().map(|e| vivo(e, e.arranque)));
    let v = acumulada(ev.iter().map(|e| vivo(e, e.voces)));
    let j = acumulada(ev.iter().map(|e| vivo(e, e.juego)));
    let x = acumulada(ev.iter().map(|e| vivo(e, e.accion)));
    let c = acumulada(ev.iter().map(|e| vivo(e, e.corte)));
    let b = acumulada(ev.iter().zip(bonus).map(|(e, &k)| vivo(e, k)));
    let d = acumulada(ev.iter().map(|e| f64::from(u8::from(e.muerto))));
    (0..n)
        .map(|centro| {
            let ini = centro.saturating_sub(ANTES as usize);
            let fin = (centro + DESPUES as usize).min(n);
            let s = |acc: &[f64]| acc[fin] - acc[ini];
            let suma = s(&m).min(3.0)
                + s(&k).min(6.0)
                + 0.8 * s(&a).min(2.0)
                + 0.8 * s(&v).min(6.0)
                + 0.6 * s(&j).min(3.0)
                + 0.15 * s(&x).min(10.0)
                + 0.5 * s(&c).min(1.0)
                + s(&b);
            let muerto = s(&d) / (fin - ini).max(1) as f64;
            suma * (1.0 - muerto).powi(2)
        })
        .collect()
}

/// Candidatos de una partida: máximos de la puntuación por ventana, separados `SEPARACION` s.
pub fn candidatos_de(p: &Partida, idx: usize, maximo: usize) -> Vec<Candidato> {
    let s = &p.senales;
    let n = s.segundos();
    if n < 20 {
        return Vec::new();
    }
    let ev = eventos(s);
    let bonus = bonus_marcas(&p.marcas, n);
    let puntos = ventanas(&ev, &bonus);
    // Fuerza de cada segundo para situar el pico (la reacción o el golpe).
    let fuerza: Vec<f32> = ev
        .iter()
        .map(|e| {
            if e.muerto {
                0.0
            } else {
                e.micro + e.intensidad + e.arranque + e.voces + e.juego
            }
        })
        .collect();
    let mut orden: Vec<usize> = (0..n).collect();
    orden.sort_by(|&a, &b| puntos[b].total_cmp(&puntos[a]));
    let mut elegidos: Vec<Candidato> = Vec::new();
    for c in orden {
        if elegidos.len() >= maximo || puntos[c] < 0.4 {
            break;
        }
        let (a, b) = (
            c.saturating_sub(ANTES as usize),
            (c + DESPUES as usize).min(n),
        );
        // El pico: el primer segundo más fuerte de la ventana (o su centro si no hay nada).
        let max = fuerza[a..b].iter().copied().fold(0.0, f32::max);
        let pico = if max > 0.0 {
            (a..b).find(|&i| fuerza[i] >= max * 0.9).unwrap_or(c)
        } else {
            c
        };
        if elegidos
            .iter()
            .any(|e| (e.pico - pico as f64).abs() < SEPARACION)
        {
            continue;
        }
        let inicio = (pico as f64 - ANTES).max(0.0);
        let fin = (pico as f64 + DESPUES).min(n as f64);
        let mut motivos = Vec::new();
        let tramo = &ev[inicio as usize..fin as usize];
        let hablado = tramo.iter().filter(|e| e.micro > 0.0).count();
        if hablado > 0 {
            let max_m = tramo
                .iter()
                .filter(|e| e.micro > 0.0)
                .map(|e| e.micro_db)
                .fold(f32::MIN, f32::max);
            let tras_silencio = if tramo.iter().any(|e| e.arranque > 0.0) {
                ", tras un silencio"
            } else {
                ""
            };
            motivos.push(format!(
                "hablas {hablado} s (máx. {max_m:+.0} dB sobre tu voz normal{tras_silencio})"
            ));
        }
        if tramo.iter().any(|e| e.voces > 0.0) {
            motivos.push("voces de Discord".into());
        }
        let max_j = tramo
            .iter()
            .filter(|e| e.juego > 0.0)
            .map(|e| e.juego_db)
            .fold(f32::MIN, f32::max);
        if max_j > 0.0 {
            motivos.push(format!("golpe del juego +{max_j:.0} dB"));
        }
        let accion = tramo.iter().filter(|e| e.accion > 0.3).count();
        if accion >= 5 {
            motivos.push(format!("juego fuerte {accion} s"));
        }
        let cortes = tramo.iter().filter(|e| e.corte > 0.0).count();
        if cortes > 0 {
            motivos.push(format!("{cortes} cortes de escena"));
        }
        for &(t, o) in &p.marcas {
            let (a, z) = match o {
                Origen::Manual => (t - 15.0, t + 15.0),
                Origen::Reaccion => (t, t + 15.0),
            };
            if a < fin && z > inicio {
                motivos.push(o.etiqueta().into());
            }
        }
        motivos.dedup();
        let clip = p
            .clips
            .iter()
            .find(|(_, a, z)| *a < fin && *z > inicio)
            .map(|(nombre, _, _)| nombre.clone());
        elegidos.push(Candidato {
            partida: idx,
            pico: pico as f64,
            inicio,
            fin,
            suma: puntos[c],
            motivos,
            clip,
            ..Candidato::default()
        });
    }
    elegidos
}

/// Reparte `total` candidatos entre las partidas: una parte según la duración de cada una
/// (al menos 1 si tiene algo) y el resto por puntuación.
pub fn repartir(
    por_partida: Vec<Vec<Candidato>>,
    duraciones: &[f64],
    total: usize,
) -> Vec<Candidato> {
    let d_total: f64 = duraciones.iter().sum::<f64>().max(1.0);
    let mut elegidos = Vec::new();
    let mut resto = Vec::new();
    for (i, mut v) in por_partida.into_iter().enumerate() {
        v.sort_by(|a, b| b.suma.total_cmp(&a.suma));
        let cupo = ((0.6 * total as f64 * duraciones[i] / d_total).floor() as usize).max(1);
        let corte = cupo.min(v.len());
        resto.extend(v.split_off(corte));
        elegidos.extend(v);
    }
    resto.sort_by(|a, b| b.suma.total_cmp(&a.suma));
    let faltan = total.saturating_sub(elegidos.len());
    elegidos.extend(resto.into_iter().take(faltan));
    elegidos.sort_by(|a, b| b.suma.total_cmp(&a.suma));
    elegidos.truncate(total);
    elegidos
}

pub fn candidatos(partidas: &[Partida], total: usize) -> Vec<Candidato> {
    let por: Vec<Vec<Candidato>> = partidas
        .iter()
        .enumerate()
        .map(|(i, p)| candidatos_de(p, i, 25))
        .collect();
    let dur: Vec<f64> = partidas.iter().map(|p| p.senales.duracion).collect();
    repartir(por, &dur, total)
}

/// Inventario en Markdown: duración, pistas, marcas y si el micro y Discord tienen sonido.
pub fn inventario(partidas: &[Partida], fallidas: &[(PathBuf, String)]) -> String {
    let mut t = String::from(
        "# Inventario\n\n| Grabación | Duración | Pistas | Marcas | Micrófono | Discord | Imagen muerta | Clips |\n\
         |---|---|---|---|---|---|---|---|\n",
    );
    let mut total = 0.0;
    for p in partidas {
        let s = &p.senales;
        total += s.duracion;
        let f9 = p.marcas.iter().filter(|m| m.1 == Origen::Manual).count();
        let re = p.marcas.len() - f9;
        let marcas = if p.marcas.is_empty() {
            "no".to_owned()
        } else {
            format!("{f9} F9 + {re} Reacción")
        };
        let pista = |n: &[Nivel]| {
            if n.is_empty() {
                return "—".to_owned();
            }
            let mut v: Vec<f32> = n.iter().map(|x| x.pico).collect();
            let p99 = percentil(&mut v, 0.99);
            let activos = n.iter().filter(|x| x.pico > -40.0).count() * 100 / n.len();
            if p99 <= -60.0 {
                format!("vacía (máx. {p99:.0} dB)")
            } else {
                format!("{activos} % con voz")
            }
        };
        let muertos =
            (0..s.segundos()).filter(|&i| s.imagen_muerta(i)).count() * 100 / s.segundos().max(1);
        t.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} % | {} |\n",
            p.nombre(),
            super::hms(s.duracion),
            s.pistas,
            marcas,
            pista(&s.micro),
            pista(&s.voces),
            muertos,
            p.clips.len()
        ));
    }
    t.push_str(&format!(
        "\n{} partidas, {} en total.\n",
        partidas.len(),
        super::hms(total)
    ));
    if !fallidas.is_empty() {
        t.push_str("\n## No se pudieron analizar\n\n");
        for (v, e) in fallidas {
            t.push_str(&format!("- {}: {e}\n", v.display()));
        }
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::momentos::senales::Clave;

    fn partida(n: usize) -> Partida {
        let base = Nivel {
            rms: -32.0,
            pico: -28.0,
        };
        let mut s = Senales {
            duracion: n as f64,
            pistas: 5,
            juego: vec![base; n],
            micro: vec![
                Nivel {
                    rms: -60.0,
                    pico: -50.0
                };
                n
            ],
            voces: vec![Nivel::default(); n],
            eco: Vec::new(),
            claves: (0..n / 2)
                .map(|k| Clave {
                    t: (2 * k) as f32,
                    mafd: 8.0,
                    corte: 2.0,
                    luz: 70.0,
                    izq: 20.0,
                })
                .collect(),
            negro: Vec::new(),
        };
        // Charla normal de fondo cada 3 s.
        for i in (0..n).step_by(3) {
            s.micro[i].pico = -30.0;
        }
        Partida {
            video: PathBuf::from(r"D:\g\AV1_2026-11-24_18-45-01.mp4"),
            senales: s,
            marcas: Vec::new(),
            clips: Vec::new(),
        }
    }

    #[test]
    fn grito_y_golpe_dan_candidatos() {
        let mut p = partida(1200);
        // Grito de 3 s en 300 s, golpe del juego en 800 s.
        for m in &mut p.senales.micro[300..303] {
            m.pico = -8.0;
        }
        p.senales.juego[800].pico = -6.0;
        let c = candidatos_de(&p, 0, 10);
        assert!(c.len() >= 2, "{c:?}");
        assert!((c[0].pico - 301.0).abs() <= 2.0, "{:?}", c[0]);
        assert!(c[0].motivos[0].starts_with("hablas "), "{:?}", c[0].motivos);
        assert!(c.iter().any(|x| (x.pico - 800.0).abs() <= 1.0));
        // La charla normal sola no da candidatos fuertes.
        assert!(c.iter().all(|x| x.suma >= 0.4));
        assert!(c[0].puntuacion() > 10);
    }

    #[test]
    fn menus_y_negro_no_cuentan() {
        let mut p = partida(600);
        for m in &mut p.senales.micro[300..304] {
            m.pico = -8.0;
        }
        // Imagen quieta (menú) alrededor del grito.
        for c in p.senales.claves.iter_mut() {
            if (270.0..330.0).contains(&c.t) {
                c.mafd = 0.1;
            }
        }
        assert!(candidatos_de(&p, 0, 10)
            .iter()
            .all(|c| (c.pico - 301.0).abs() > 20.0));
    }

    #[test]
    fn el_juego_oido_por_el_micro_no_cuenta() {
        let mut p = partida(600);
        for m in &mut p.senales.micro[300..306] {
            m.pico = -6.0;
        }
        let tu_voz = candidatos_de(&p, 0, 10);
        assert!(tu_voz.iter().any(|c| (c.pico - 302.0).abs() <= 4.0));
        // Mismo pico, pero el micrófono solo está oyendo el juego.
        p.senales.eco = vec![0.0; 600];
        for e in &mut p.senales.eco[295..310] {
            *e = 0.9;
        }
        let ev = eventos(&p.senales);
        assert!(ev[300..306]
            .iter()
            .all(|e| e.micro == 0.0 && e.arranque == 0.0));
        // (La charla de después cuenta como arranque tras un silencio, pero el pico ya no está.)
        assert!(candidatos_de(&p, 0, 10)
            .iter()
            .all(|c| (c.pico - 302.0).abs() > 4.0));
    }

    #[test]
    fn salir_del_mapa_no_es_un_golpe() {
        let mut p = partida(900);
        // 120 s de mapa (juego apagado a −54 dB, imagen moviéndose) y vuelve el sonido.
        for n in &mut p.senales.juego[400..520] {
            *n = Nivel {
                rms: -54.0,
                pico: -51.0,
            };
        }
        let ev = eventos(&p.senales);
        assert!(ev[520..530].iter().all(|e| e.juego == 0.0), "{:?}", ev[520]);
        assert!(ev[520..600].iter().all(|e| e.accion == 0.0));
        // Un golpe de verdad jugando sí cuenta.
        p.senales.juego[700].pico = -8.0;
        assert!(eventos(&p.senales)[700].juego > 0.5);
    }

    #[test]
    fn f9_pesa_mas_que_reaccion() {
        let mut p = partida(1200);
        p.marcas = vec![(200.0, Origen::Reaccion), (700.0, Origen::Manual)];
        p.clips = vec![("Clip AV1_x.mp4".into(), 690.0, 720.0)];
        let c = candidatos_de(&p, 0, 10);
        assert!((c[0].pico - 700.0).abs() <= 15.0, "{c:?}");
        assert!(c[0].motivos.contains(&"Clip (F9)".to_owned()));
        assert_eq!(c[0].clip.as_deref(), Some("Clip AV1_x.mp4"));
        let r = c
            .iter()
            .find(|x| x.motivos.contains(&"Reacción".to_owned()));
        assert!(r.is_some_and(|r| r.suma < c[0].suma));
    }

    #[test]
    fn reparte_entre_partidas() {
        let mk = |p: usize, s: f64| Candidato {
            partida: p,
            suma: s,
            ..Candidato::default()
        };
        let a: Vec<Candidato> = (0..10).map(|i| mk(0, 10.0 + f64::from(i))).collect();
        let b = vec![mk(1, 1.0), mk(1, 0.9)];
        let r = repartir(vec![a, b], &[10_000.0, 600.0], 6);
        assert_eq!(r.len(), 6);
        // La partida corta tiene al menos uno aunque puntúe poco.
        assert!(r.iter().any(|c| c.partida == 1));
        assert!(r.windows(2).all(|w| w[0].suma >= w[1].suma));
    }

    #[test]
    fn percentiles_y_sonido() {
        let mut v = vec![5.0, 1.0, 3.0, 2.0, 4.0];
        assert_eq!(percentil(&mut v, 0.5), 3.0);
        assert_eq!(percentil(&mut [], 0.5), -90.0);
        assert!(!tiene_sonido(&[Nivel::default(); 100]));
        let mut n = vec![Nivel::default(); 100];
        n[3].pico = -20.0;
        n[4].pico = -20.0;
        assert!(tiene_sonido(&n));
        let inv = inventario(&[partida(100)], &[(PathBuf::from("x.mp4"), "roto".into())]);
        assert!(
            inv.contains("| AV1_2026-11-24_18-45-01 | 0:01:40 | 5 | no |"),
            "{inv}"
        );
        assert!(inv.contains("vacía") && inv.contains("x.mp4: roto"));
    }
}
