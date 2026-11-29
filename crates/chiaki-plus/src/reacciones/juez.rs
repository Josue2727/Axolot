// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Decide cuándo hay una reacción con lo que [`crate::sonidos`] oye cada 0,48 s: una risa o un
//! grito sostenidos (en 2 de las últimas 3 ventanas, o uno muy claro), o hablar mucho más fuerte
//! que tu voz normal (que se aprende sola de los ratos en que solo hablas). Hablar normal,
//! toser, la música o los golpes no cuentan. Sin E/S: se prueba solo.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::sonidos::clase;

/// Mínimo entre dos clips automáticos.
pub const PAUSA: Duration = Duration::from_secs(45);
/// Por debajo de esto no hay reacción (ruido de fondo, algo lejos del micrófono).
pub const MINIMO_DB: f32 = -50.0;
/// Lo mínimo de «grito» para que hablar muy fuerte cuente.
const GRITO_MIN: f32 = 0.12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tipo {
    Risa,
    Grito,
}

impl Tipo {
    pub fn nombre(self) -> &'static str {
        match self {
            Tipo::Risa => "laugh",
            Tipo::Grito => "shout",
        }
    }
}

/// Qué cuenta como reacción (`plus/reacciones_que`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Que {
    Todo,
    Risas,
    Gritos,
}

impl Que {
    pub const IDS: [&'static str; 3] = ["todo", "risas", "gritos"];

    pub fn desde(s: &str) -> Que {
        match s {
            "risas" => Que::Risas,
            "gritos" => Que::Gritos,
            _ => Que::Todo,
        }
    }
}

/// `plus/reacciones_sensibilidad`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sensibilidad {
    Baja,
    Media,
    Alta,
}

impl Sensibilidad {
    pub const IDS: [&'static str; 3] = ["baja", "media", "alta"];

    pub fn desde(s: &str) -> Sensibilidad {
        match s {
            "baja" => Sensibilidad::Baja,
            "alta" => Sensibilidad::Alta,
            _ => Sensibilidad::Media,
        }
    }

    /// Probabilidad mínima de risa o de grito en una ventana. YAMNet da menos a los gritos
    /// (las clases de AudioSet de gritos son más difíciles), así que su umbral es más bajo.
    fn umbral(self, t: Tipo) -> f32 {
        match (self, t) {
            (Sensibilidad::Alta, Tipo::Risa) => 0.25,
            (Sensibilidad::Media, Tipo::Risa) => 0.35,
            (Sensibilidad::Baja, Tipo::Risa) => 0.5,
            (Sensibilidad::Alta, Tipo::Grito) => 0.2,
            (Sensibilidad::Media, Tipo::Grito) => 0.25,
            (Sensibilidad::Baja, Tipo::Grito) => 0.4,
        }
    }

    /// dB por encima de tu voz normal para que hablar fuerte cuente como grito.
    fn margen_db(self) -> f32 {
        match self {
            Sensibilidad::Alta => 8.0,
            Sensibilidad::Media => 11.0,
            Sensibilidad::Baja => 14.0,
        }
    }
}

/// Lo que importa de una ventana de 0,96 s.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ventana {
    pub risa: f32,
    pub grito: f32,
    pub voz: f32,
    pub nivel_db: f32,
}

impl Ventana {
    /// Desde las 521 probabilidades de YAMNet. Las clases de un grupo (risa, carcajada,
    /// risita…) suelen salir juntas y repartidas: cuenta la probabilidad de que sea alguna.
    pub fn de(p: &[f32], nivel_db: f32) -> Ventana {
        let alguna = |ids: &[usize]| {
            1.0 - ids
                .iter()
                .map(|&i| 1.0 - p.get(i).copied().unwrap_or(0.0).clamp(0.0, 1.0))
                .product::<f32>()
        };
        Ventana {
            risa: alguna(&clase::RISAS),
            grito: alguna(&clase::GRITOS),
            voz: p.get(clase::VOZ).copied().unwrap_or(0.0),
            nivel_db,
        }
    }
}

pub struct Juez {
    que: Que,
    sens: Sensibilidad,
    ultimas: VecDeque<Ventana>,
    /// Tu volumen al hablar normal (dBFS), si ya se oyó.
    voz_db: Option<f32>,
    ultimo: Option<Instant>,
}

impl Juez {
    pub fn nuevo(que: Que, sens: Sensibilidad) -> Juez {
        Juez {
            que,
            sens,
            ultimas: VecDeque::with_capacity(4),
            voz_db: None,
            ultimo: None,
        }
    }

    pub fn voz_db(&self) -> Option<f32> {
        self.voz_db
    }

    /// Una ventana nueva. `Some` si es una reacción (y empieza la pausa).
    pub fn ventana(&mut self, v: Ventana, ahora: Instant) -> Option<Tipo> {
        // Solo voz, sin risa ni grito: así hablas normalmente (media de unos 5 s).
        if v.voz >= 0.6 && v.risa < 0.15 && v.grito < 0.1 && v.nivel_db > MINIMO_DB - 10.0 {
            self.voz_db = Some(match self.voz_db {
                None => v.nivel_db,
                Some(r) => r + (v.nivel_db - r) * 0.1,
            });
        }
        if self.ultimas.len() == 3 {
            self.ultimas.pop_front();
        }
        self.ultimas.push_back(v);
        if v.nivel_db < MINIMO_DB {
            return None;
        }
        if self.ultimo.is_some_and(|t| ahora.duration_since(t) < PAUSA) {
            return None;
        }
        // Sostenido (2 de las últimas 3) o muy claro (una sola, 0,25 más).
        let hay = |tipo: Tipo, f: fn(&Ventana) -> f32| {
            let u = self.sens.umbral(tipo);
            f(&v) >= u + 0.25
                || self
                    .ultimas
                    .iter()
                    .filter(|w| w.nivel_db >= MINIMO_DB && f(w) >= u)
                    .count()
                    >= 2
        };
        let risa = self.que != Que::Gritos && hay(Tipo::Risa, |w| w.risa);
        let grito_por_clase = self.que != Que::Risas && hay(Tipo::Grito, |w| w.grito);
        // Gritar palabras mucho más fuerte que tu voz normal, en las 2 últimas. YAMNet lo oye
        // sobre todo como voz, pero algo de grito tiene que oír: hablar fuerte sin más no
        // cuenta (tu volumen al hablar varía mucho: medido, de −38 a −14 dBFS).
        let grito_por_volumen = self.que != Que::Risas
            && self.voz_db.is_some_and(|r| {
                let alto = r + self.sens.margen_db();
                self.ultimas.len() >= 2
                    && self
                        .ultimas
                        .iter()
                        .rev()
                        .take(2)
                        .all(|w| w.nivel_db >= alto && w.grito >= GRITO_MIN && w.voz + w.grito >= 0.5)
            });
        let tipo = if risa {
            Tipo::Risa
        } else if grito_por_clase || grito_por_volumen {
            Tipo::Grito
        } else {
            return None;
        };
        self.ultimo = Some(ahora);
        self.ultimas.clear();
        Some(tipo)
    }

    /// Lo que oye el micrófono es el juego por los parlantes: no cuenta (y se olvida).
    pub fn descartar(&mut self) {
        self.ultimas.clear();
    }

    /// Para cuando una reacción no llegó a ser clip (p. ej. era el juego): sin pausa.
    pub fn sin_pausa(&mut self) {
        self.ultimo = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SALTO: Duration = Duration::from_millis(480);

    fn v(risa: f32, grito: f32, voz: f32, nivel_db: f32) -> Ventana {
        Ventana {
            risa,
            grito,
            voz,
            nivel_db,
        }
    }

    /// Pasa las ventanas y devuelve las reacciones.
    fn pasar(j: &mut Juez, t: &mut Instant, ventanas: &[Ventana]) -> Vec<Tipo> {
        ventanas
            .iter()
            .filter_map(|&w| {
                *t += SALTO;
                j.ventana(w, *t)
            })
            .collect()
    }

    fn hablar(n: usize, db: f32) -> Vec<Ventana> {
        vec![v(0.02, 0.03, 0.95, db); n]
    }

    #[test]
    fn hablar_toser_y_el_silencio_no_son_reacciones() {
        let mut j = Juez::nuevo(Que::Todo, Sensibilidad::Alta);
        let mut t = Instant::now();
        let mut todo = hablar(40, -30.0);
        todo.extend(vec![v(0.0, 0.0, 0.0, -80.0); 20]);
        todo.extend([v(0.05, 0.1, 0.3, -18.0)]); // una tos fuerte
        todo.extend(hablar(40, -32.0));
        // Una risita suelta mientras hablas.
        todo.extend([v(0.2, 0.0, 0.7, -30.0)]);
        assert!(pasar(&mut j, &mut t, &todo).is_empty());
        let r = j.voz_db().unwrap();
        assert!((-33.0..-29.0).contains(&r), "{r}");
    }

    #[test]
    fn una_risa_sostenida_o_muy_clara_si() {
        let mut j = Juez::nuevo(Que::Todo, Sensibilidad::Media);
        let mut t = Instant::now();
        let risa = [v(0.4, 0.0, 0.3, -28.0), v(0.1, 0.0, 0.5, -28.0), v(0.45, 0.0, 0.2, -27.0)];
        assert_eq!(pasar(&mut j, &mut t, &risa), vec![Tipo::Risa]);
        // Otra enseguida: en pausa.
        assert!(pasar(&mut j, &mut t, &[v(0.9, 0.0, 0.0, -20.0)]).is_empty());
        // Pasada la pausa, una muy clara basta.
        t += PAUSA;
        assert_eq!(
            pasar(&mut j, &mut t, &[v(0.65, 0.0, 0.1, -25.0)]),
            vec![Tipo::Risa]
        );
    }

    #[test]
    fn gritar_mucho_mas_fuerte_que_tu_voz_cuenta_como_grito() {
        let mut j = Juez::nuevo(Que::Todo, Sensibilidad::Media);
        let mut t = Instant::now();
        assert!(pasar(&mut j, &mut t, &hablar(30, -32.0)).is_empty());
        // Hablar un poco más fuerte (6 dB) no.
        assert!(pasar(&mut j, &mut t, &hablar(4, -26.0)).is_empty());
        // «¡¡NOOO!!» a +14 dB, que YAMNet oye como voz: sí, a la segunda ventana.
        let grito = [v(0.0, 0.2, 0.8, -18.0), v(0.0, 0.25, 0.7, -17.0)];
        assert_eq!(pasar(&mut j, &mut t, &grito), vec![Tipo::Grito]);
    }

    #[test]
    fn sin_haber_oido_tu_voz_solo_cuenta_lo_reconocido() {
        let mut j = Juez::nuevo(Que::Todo, Sensibilidad::Media);
        let mut t = Instant::now();
        // Fuerte, pero sin referencia de tu voz (no fue «solo hablar»): no.
        assert!(pasar(&mut j, &mut t, &[v(0.0, 0.1, 0.55, -10.0); 3]).is_empty());
        assert_eq!(j.voz_db(), None);
        assert_eq!(
            pasar(&mut j, &mut t, &[v(0.0, 0.5, 0.3, -15.0), v(0.0, 0.4, 0.3, -15.0)]),
            vec![Tipo::Grito]
        );
    }

    #[test]
    fn solo_risas_o_solo_gritos_y_la_sensibilidad() {
        let risa = [v(0.45, 0.0, 0.2, -25.0); 2];
        let grito = [v(0.0, 0.35, 0.2, -20.0); 2];
        let mut t = Instant::now();
        let mut j = Juez::nuevo(Que::Gritos, Sensibilidad::Media);
        assert!(pasar(&mut j, &mut t, &risa).is_empty());
        assert_eq!(pasar(&mut j, &mut t, &grito), vec![Tipo::Grito]);
        let mut j = Juez::nuevo(Que::Risas, Sensibilidad::Media);
        assert!(pasar(&mut j, &mut t, &grito).is_empty());
        assert_eq!(pasar(&mut j, &mut t, &risa), vec![Tipo::Risa]);
        // En baja, 0,45 no alcanza.
        let mut j = Juez::nuevo(Que::Todo, Sensibilidad::Baja);
        assert!(pasar(&mut j, &mut t, &risa).is_empty());
        let mut j = Juez::nuevo(Que::Todo, Sensibilidad::Alta);
        assert_eq!(
            pasar(&mut j, &mut t, &[v(0.3, 0.0, 0.2, -25.0); 2]),
            vec![Tipo::Risa]
        );
    }

    #[test]
    fn muy_bajo_no_cuenta_y_lo_descartado_se_olvida() {
        let mut j = Juez::nuevo(Que::Todo, Sensibilidad::Alta);
        let mut t = Instant::now();
        assert!(pasar(&mut j, &mut t, &[v(0.9, 0.0, 0.0, -60.0); 3]).is_empty());
        assert!(pasar(&mut j, &mut t, &[v(0.3, 0.0, 0.0, -25.0)]).is_empty());
        j.descartar();
        assert!(pasar(&mut j, &mut t, &[v(0.3, 0.0, 0.0, -25.0)]).is_empty());
    }

    #[test]
    fn lee_las_clases_de_yamnet() {
        let mut p = vec![0.0f32; 521];
        p[0] = 0.7;
        p[17] = 0.4;
        p[11] = 0.6;
        p[14] = 0.99; // risa de bebé: no cuenta
        let w = Ventana::de(&p, -20.0);
        let cerca = |a: f32, b: f32| (a - b).abs() < 1e-5;
        assert!(cerca(w.voz, 0.7) && cerca(w.risa, 0.4) && cerca(w.grito, 0.6), "{w:?}");
        // Risa 0,3 + carcajada 0,3 + risita 0,2: «alguna» = 1 − 0,7 · 0,7 · 0,8 = 0,608.
        p[13] = 0.3;
        p[17] = 0.3;
        p[18] = 0.2;
        assert!(cerca(Ventana::de(&p, -20.0).risa, 0.608));
        assert_eq!(Que::desde("risas"), Que::Risas);
        assert_eq!(Que::desde("?"), Que::Todo);
        assert_eq!(Sensibilidad::desde("alta"), Sensibilidad::Alta);
        assert_eq!(Sensibilidad::desde(""), Sensibilidad::Media);
    }
}
