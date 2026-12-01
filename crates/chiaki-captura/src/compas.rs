// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
// Extra: módulo nuevo de Axolot.
//! El compás de la fluidez: a qué hora se muestra cada imagen, real o intermedia.
//!
//! Medido en un monitor de 165 Hz con un juego a 30 fps (antes de esto): cada imagen salía
//! anclada a la hora en que llegó su fotograma, que por la capturadora llega desparejo (17 y
//! 50 ms en vez de 33 y 33, más el ruido del USB), y además esperaba el refresco fijo del monitor
//! (2 o 3 refrescos cada una). Aquí se arregla lo primero:
//!
//! 1. **Período del transporte** (`T`): cada cuánto llega un fotograma de la capturadora,
//!    repetido o no (16,7 ms a 60 Hz). Es la mediana de los últimos.
//! 2. **Reparar el compás**: una recta por mínimos cuadrados con las llegadas de los últimos
//!    fotogramas distintos (de 6 a 16, cada uno con su número de paso: si el juego se salta uno,
//!    el paso salta dos) da el intervalo de verdad del juego. Cada fotograma toma la hora que le
//!    tocaba (la reparada del anterior más ese intervalo), enganchada en fase (más una décima de
//!    lo que se adelantó o atrasó) y nunca a más de un `T` de su llegada. Si llega demasiado
//!    lejos (a más de 1,1 `T` si el juego va más lento que la capturadora, a más de 0,35 `T` si
//!    no), se muestra a su hora de llegada y no entra en la recta; tres seguidos así, o el
//!    intervalo medio de los últimos cuatro lejos de la recta, son otro ritmo (el juego pasó de
//!    30 a 60, por ejemplo): la recta empieza de nuevo con los últimos.
//! 3. **Retraso fijo** (`D`): cada real se muestra en su hora reparada más `D`, y sus
//!    intermedias, repartidas a partes iguales entre el real anterior y él. `D` es lo justo para
//!    que la primera intermedia esté hecha a su hora: sube al momento si hace falta y baja
//!    despacio, para no cambiar el paso a cada rato. Con ×2 suma lo mismo que antes (medio
//!    intervalo).
//!
//! Lo segundo (el refresco fijo) lo arregla `Pantalla` presentando sin esperar el refresco
//! cuando el monitor tiene FreeSync encendido (ver `vrr.rs`).
//!
//! Ideas tomadas de PushFPS (`PushPacingRepair`: recta, tolerancias y enganche de fase; es
//! GPL-3.0, el código es propio) y de Veyra (ancla de presentación suavizada).

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Fotogramas distintos con los que se traza la recta.
const VENTANA: usize = 16;
/// Con menos no se traza (sigue la pendiente que había).
const MINIMO: usize = 6;
/// Intervalos de llegada (de todos los fotogramas) para el período del transporte.
const VENTANA_TRANSPORTE: usize = 31;
/// Si el intervalo es al menos esto por el período del transporte, el juego va más lento que
/// la capturadora (30 fps por una de 60): llegan desparejos y se acepta más desvío.
const LENTO: f64 = 1.4;
const TOLERANCIA_LENTO: f64 = 1.1;
const TOLERANCIA_PAREJO: f64 = 0.35;
/// Cuánto se corrige la fase hacia la llegada en cada fotograma. Con 17/50 ms queda un vaivén
/// de ±0,4 ms (con 0,2, de ±0,9 ms).
const FASE: f64 = 0.1;
/// Fotogramas seguidos fuera de la recta que son otro ritmo (y no un tirón).
const SALTOS: usize = 3;
/// Últimas llegadas con las que se mira si el juego cambió de ritmo (cuatro intervalos).
const RECIENTES: usize = 5;
/// Intervalo medio de los últimos, en veces el de la recta, que ya es otro ritmo: 30 → 60 da
/// 0,5; un fotograma saltado entre cuatro, 1,25.
const OTRO_RITMO_MENOS: f64 = 0.7;
const OTRO_RITMO_MAS: f64 = 1.45;
/// Lo que tarda la GPU en hacer la primera intermedia (s), más 1 ms por cada una de más.
const MARGEN: f64 = 0.002;
/// Holgura del retraso sobre lo que hizo falta en los últimos tramos (s).
const COLCHON: f64 = 0.002;
/// Parte de lo que sobra que se quita del retraso en cada fotograma.
const BAJADA: f64 = 0.05;
/// Tramos que se miran para saber cuánto retraso hace falta.
const VENTANA_RETRASO: usize = 32;
/// Tramos tras un cambio de ritmo o de multiplicador en los que el retraso baja rápido (hasta
/// un cuarto de paso por tramo) en vez de despacio.
const AJUSTE: u32 = 8;
/// Cambio del intervalo del juego que cuenta como otro ritmo para el retraso.
const OTRO_RITMO: f64 = 0.25;
/// Más que esto entre dos distintos es un corte (s): menos de 10 fps.
const CORTE: f64 = 0.1;
/// Un fotograma que llega a la GPU más de esto (en intervalos) después de su hora va atrasado.
/// A tiempo nunca pasa de medio intervalo y pico (lo que tarda en subir más lo que se repara).
const ATRASADO: f64 = 1.0;

/// Cuándo mostrar lo de un fotograma distinto.
#[derive(Debug, Clone, PartialEq)]
pub enum Plan {
    /// Primer fotograma o después de un corte: el real ya, sin intermedias.
    Ya,
    /// Las intermedias (en orden) y el real, cada una a su hora.
    Horas {
        intermedias: Vec<Instant>,
        real: Instant,
    },
}

/// El tramo entre el real anterior y el nuevo, en segundos desde `origen`.
#[derive(Debug, Clone, Copy)]
struct Tramo {
    previa: f64,
    reparada: f64,
}

#[derive(Debug, Default)]
pub struct Compas {
    origen: Option<Instant>,
    /// Intervalos de llegada de todos los fotogramas (s).
    transporte: VecDeque<f64>,
    ultima_llegada: Option<f64>,
    /// (paso, llegada en s) de los distintos que entran en la recta.
    muestras: VecDeque<(f64, f64)>,
    /// Llegadas seguidas que quedaron fuera de la recta.
    fuera: Vec<f64>,
    /// Llegada del último distinto (s).
    ultima: Option<f64>,
    /// Llegadas de los últimos distintos (s).
    recientes: VecDeque<f64>,
    /// Hora reparada del último distinto.
    reparada: Option<f64>,
    /// Intervalo entre distintos según la recta (s).
    pendiente: Option<f64>,
    /// El tramo del último [`Compas::reparar`] (`None`: corte).
    tramo: Option<Tramo>,
    retraso: f64,
    /// El retraso que hizo falta en cada uno de los últimos tramos (s).
    necesidades: VecDeque<f64>,
    n: u32,
    /// Intervalo del juego con el que se eligió el retraso.
    paso_retraso: Option<f64>,
    /// Tramos que quedan de bajada rápida del retraso.
    ajuste: u32,
    /// Fotogramas con la hora reparada y saltos (para el registro).
    pub reparados: u64,
    pub sin_reparar: u64,
}

impl Compas {
    fn segundos(&mut self, t: Instant) -> f64 {
        let o = *self.origen.get_or_insert(t);
        match t.checked_duration_since(o) {
            Some(d) => d.as_secs_f64(),
            None => -(o - t).as_secs_f64(),
        }
    }

    fn instante(&self, s: f64) -> Instant {
        let o = self.origen.unwrap_or_else(Instant::now);
        if s >= 0.0 {
            o + Duration::from_secs_f64(s)
        } else {
            o.checked_sub(Duration::from_secs_f64(-s)).unwrap_or(o)
        }
    }

    /// Llega un fotograma de la capturadora (también los repetidos).
    pub fn fotograma(&mut self, t: Instant) {
        let x = self.segundos(t);
        if let Some(u) = self.ultima_llegada {
            let d = x - u;
            if d > 0.0 && d < CORTE {
                if self.transporte.len() == VENTANA_TRANSPORTE {
                    self.transporte.pop_front();
                }
                self.transporte.push_back(d);
            }
        }
        self.ultima_llegada = Some(x);
    }

    /// Período del transporte (s): la mediana de los últimos intervalos; sin datos, 1/60.
    pub fn periodo(&self) -> f64 {
        if self.transporte.is_empty() {
            return 1.0 / 60.0;
        }
        let mut v: Vec<f64> = self.transporte.iter().copied().collect();
        v.sort_by(f64::total_cmp);
        v[v.len() / 2].clamp(0.003, 0.05)
    }

    /// Fotogramas distintos por segundo: de la recta, o de lo que va desde el último cambio.
    pub fn fps(&self) -> Option<f64> {
        let b = self.pendiente.or_else(|| {
            let (a, z) = (self.muestras.front()?, self.muestras.back()?);
            (self.muestras.len() >= 3 && z.0 > a.0).then(|| (z.1 - a.1) / (z.0 - a.0))
        })?;
        (b > 0.0).then(|| 1.0 / b)
    }

    /// ¿Ya hay recta (se sabe el ritmo del juego con unos cuantos fotogramas)?
    pub fn con_recta(&self) -> bool {
        self.pendiente.is_some()
    }

    /// Corte (sin señal, cambio de modo): lo que llegue después empieza de cero.
    pub fn reiniciar(&mut self) {
        self.muestras.clear();
        self.fuera.clear();
        self.recientes.clear();
        self.ultima = None;
        self.reparada = None;
        self.pendiente = None;
        self.ultima_llegada = None;
        self.tramo = None;
    }

    /// Empieza la recta de nuevo con las llegadas de `desde` (pasos seguidos).
    fn recta_nueva(&mut self, desde: &[f64]) {
        self.muestras = desde.iter().enumerate().map(|(i, &x)| (i as f64, x)).collect();
        self.fuera.clear();
        self.pendiente = None;
    }

    /// Llega un fotograma distinto (`s`, su llegada): repara su hora. Devuelve el intervalo con
    /// el real anterior, o `None` si es el primero o hubo un corte (no se interpola).
    pub fn reparar(&mut self, s: Instant) -> Option<Duration> {
        let x = self.segundos(s);
        let t = self.periodo();
        let previa = match (self.ultima, self.reparada) {
            (Some(u), Some(r)) if x > u && x - u <= CORTE => r,
            _ => {
                self.recta_nueva(&[x]);
                self.recientes.clear();
                self.recientes.push_back(x);
                self.ultima = Some(x);
                self.reparada = Some(x);
                self.tramo = None;
                return None;
            }
        };
        self.ultima = Some(x);
        if self.recientes.len() == RECIENTES {
            self.recientes.pop_front();
        }
        self.recientes.push_back(x);
        // ¿Otro ritmo? El intervalo medio de los últimos, lejos del de la recta: la recta
        // empieza de nuevo con los dos anteriores (este entra abajo).
        if let (Some(b), Some(a), Some(z)) =
            (self.pendiente, self.recientes.front(), self.recientes.back())
            && self.recientes.len() == RECIENTES
        {
            let medio = (z - a) / (RECIENTES - 1) as f64;
            if medio < OTRO_RITMO_MENOS * b || medio > OTRO_RITMO_MAS * b {
                let n = self.recientes.len();
                let ultimos: Vec<f64> = self.recientes.range(n - 3..n - 1).copied().collect();
                self.recta_nueva(&ultimos);
            }
        }
        let ultimo_paso = self.muestras.back().map_or(-1.0, |m| m.0);
        let linea = if self.muestras.len() >= MINIMO {
            recta(&self.muestras)
        } else {
            None
        };
        if let Some((_, b)) = linea {
            self.pendiente = Some(b);
        }
        let r = match linea {
            Some((a, b)) => {
                // Los pasos desde el anterior según la recta (si el juego se saltó uno, dos), al
                // menos uno. Contra la recta y no contra la llegada anterior: con 17/50 ms, 50
                // desde una que llegó temprano son 1,5 pasos.
                let pasos = ((x - a) / b - ultimo_paso).round().max(1.0);
                let esperada = previa + b * pasos;
                let desvio = x - esperada;
                let tolerancia = if b >= LENTO * t {
                    TOLERANCIA_LENTO
                } else {
                    TOLERANCIA_PAREJO
                } * t;
                if desvio.abs() <= tolerancia {
                    self.fuera.clear();
                    if self.muestras.len() == VENTANA {
                        self.muestras.pop_front();
                    }
                    self.muestras.push_back((ultimo_paso + pasos, x));
                    self.reparados += 1;
                    (esperada + FASE * desvio)
                        .clamp(x - t, x + t)
                        .max(previa + b / 2.0)
                } else {
                    // Fuera: un tirón, o el juego cambió de ritmo si se repite.
                    self.sin_reparar += 1;
                    self.fuera.push(x);
                    if self.fuera.len() >= SALTOS {
                        let fuera = std::mem::take(&mut self.fuera);
                        self.recta_nueva(&fuera);
                    }
                    x.max(previa + 0.001)
                }
            }
            None => {
                // Pocos para trazar la recta: a su hora de llegada.
                self.sin_reparar += 1;
                self.muestras.push_back((ultimo_paso + 1.0, x));
                x.max(previa + 0.001)
            }
        };
        self.reparada = Some(r);
        self.tramo = Some(Tramo {
            previa,
            reparada: r,
        });
        Some(Duration::from_secs_f64(r - previa))
    }

    /// Las horas del último fotograma reparado con `n − 1` intermedias (`n` = 1: solo el real).
    /// `ahora`: cuando ya están mandadas a la GPU.
    pub fn horario(&mut self, ahora: Instant, n: u32) -> Plan {
        let n = n.max(1);
        let ya = self.segundos(ahora);
        let Some(Tramo { previa, reparada }) = self.tramo.take() else {
            // Se muestra ya. Lo que tardó este (crear el motor, por ejemplo) no cuenta para el
            // retraso: el siguiente lo sube a lo justo.
            self.retraso = 0.0;
            self.necesidades.clear();
            self.n = 1;
            self.paso_retraso = None;
            return Plan::Ya;
        };
        let i = reparada - previa;
        if ya - reparada > ATRASADO * i {
            // Llega a la GPU más de un intervalo tarde (el visor se trabó, o llegan de a
            // montones tras crear el motor): se muestra ya, sin intermedias, y no cuenta para el
            // retraso (si contara, quedaría alto mucho rato).
            return Plan::Ya;
        }
        let paso = i / f64::from(n);
        let limite = ya + MARGEN + 0.001 * f64::from(n - 1);
        // El retraso mínimo para que la primera imagen del tramo esté hecha a su hora.
        let necesita = limite - (previa + paso);
        // Otro ritmo del juego (30 → 60) u otro multiplicador: lo que hacía falta antes ya no
        // sirve. Se va a lo justo rápido, sin que la primera imagen nueva quede antes que la
        // última ya programada (medio paso después como mínimo).
        let otro_ritmo = match (self.pendiente, self.paso_retraso) {
            (Some(b), Some(p)) => (b / p - 1.0).abs() > OTRO_RITMO,
            _ => false,
        };
        if self.paso_retraso.is_none() || otro_ritmo {
            self.paso_retraso = self.pendiente;
        }
        if n != self.n || otro_ritmo {
            self.necesidades.clear();
            self.retraso = (necesita + COLCHON).max(self.retraso - paso / 2.0);
            self.n = n;
            self.ajuste = AJUSTE;
        }
        if self.necesidades.len() == VENTANA_RETRASO {
            self.necesidades.pop_front();
        }
        self.necesidades.push_back(necesita);
        if necesita > self.retraso {
            self.retraso = necesita + COLCHON;
        } else {
            // Baja despacio hacia lo que hizo falta en los últimos tramos (no a cada uno: con
            // llegadas desparejas el paso cambiaría a cada fotograma).
            let objetivo = self.necesidades.iter().copied().fold(f64::MIN, f64::max) + COLCHON;
            if self.retraso > objetivo {
                let sobra = self.retraso - objetivo;
                self.retraso -= if self.ajuste > 0 {
                    sobra.min(paso / 4.0).max(sobra * BAJADA)
                } else {
                    sobra * BAJADA
                };
            }
        }
        self.ajuste = self.ajuste.saturating_sub(1);
        let base = previa + self.retraso;
        Plan::Horas {
            intermedias: (1..n)
                .map(|j| self.instante(base + paso * f64::from(j)))
                .collect(),
            real: self.instante(base + i),
        }
    }

    /// Retraso actual sobre la hora reparada (para las estadísticas).
    pub fn retraso(&self) -> Duration {
        Duration::from_secs_f64(self.retraso.max(0.0))
    }
}

/// Extra: qué fotogramas de la capturadora cuentan como imágenes nuevas del juego.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cadencia {
    /// Los que cambian (salvo el ruido de la capturadora).
    #[default]
    Auto,
    /// Juego fijo a 30 por una capturadora a 60: uno de cada dos, siempre al mismo compás,
    /// aunque la escena se quede quieta o el ruido haga parecer distinto al repetido. Idea del
    /// modo «60→30» de PushFPS.
    Treinta,
}

impl Cadencia {
    pub const TODAS: [Cadencia; 2] = [Cadencia::Auto, Cadencia::Treinta];

    pub fn de_clave(s: &str) -> Cadencia {
        match s.trim() {
            "30" => Cadencia::Treinta,
            _ => Cadencia::Auto,
        }
    }

    pub fn clave(self) -> &'static str {
        match self {
            Cadencia::Auto => "auto",
            Cadencia::Treinta => "30",
        }
    }
}

/// Extra: ajustes de la fluidez (Ajustes → Extras → Visor de capturadora).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AjustesFluidez {
    /// Imágenes por cada imagen del juego: 0 = automático; si no, de 2 a 4 (×2 a ×4).
    pub multiplicador: u32,
    /// Candado del HUD (ver `cerrojo.rs`).
    pub hud: bool,
    pub cadencia: Cadencia,
}

impl Default for AjustesFluidez {
    fn default() -> AjustesFluidez {
        AjustesFluidez {
            multiplicador: 0,
            hud: true,
            cadencia: Cadencia::Auto,
        }
    }
}

/// Extra: las claves del multiplicador en Ajustes («auto», «2», «3», «4»).
pub const MULTIPLICADORES: [&str; 4] = ["auto", "2", "3", "4"];

/// Extra: el multiplicador de una clave de Ajustes (0 = automático).
pub fn multiplicador_de_clave(s: &str) -> u32 {
    s.trim()
        .parse::<u32>()
        .ok()
        .filter(|n| (2..=4).contains(n))
        .unwrap_or(0)
}

/// Imágenes por segundo que entran por cada Hz del monitor: con Hz fijos, un poco más por el
/// redondeo (59,94 × 2 en 120 Hz); con FreeSync, un poco menos que el máximo (por encima, el
/// monitor deja de seguir a las imágenes).
const MARGEN_HZ: f64 = 1.02;
const MARGEN_VRR: f64 = 0.92;

/// Extra: imágenes por tramo (1 = solo el real) para un juego a `fps` en un monitor de `hz`.
/// `pedido`: 0 = automático; `maximo`: lo que da el motor (2 con FRC; hasta 5 con la IA);
/// `vrr`: el monitor tiene FreeSync encendido.
///
/// En automático: con FreeSync, la mayor (hasta ×4) que entre en los Hz del monitor (30 fps en
/// 165 Hz: ×4 = 120); con Hz fijos, la que dé un múltiplo exacto de los Hz si hay (30 fps en
/// 120 Hz: ×4; 60 en 120: ×2), si no ×2. Lo pedido se baja hasta que entre. Sin datos aún, ×2
/// como mucho.
pub fn multiplicador(
    pedido: u32,
    maximo: u32,
    fps: Option<f64>,
    hz: Option<u32>,
    vrr: bool,
) -> u32 {
    let maximo = maximo.max(1);
    let quiere = if pedido == 0 {
        maximo.min(4)
    } else {
        pedido.min(maximo)
    };
    let (Some(fps), Some(hz)) = (fps.filter(|f| *f > 1.0), hz) else {
        return quiere.min(2);
    };
    let hz = f64::from(hz);
    let entra = |n: u32| fps * f64::from(n) <= hz * if vrr { MARGEN_VRR } else { MARGEN_HZ };
    if pedido != 0 || vrr {
        return (2..=quiere).rev().find(|&n| entra(n)).unwrap_or(1);
    }
    let exacto = |n: u32| {
        let r = hz / (fps * f64::from(n));
        r.round() >= 1.0 && (r - r.round()).abs() < 0.05
    };
    (2..=quiere)
        .rev()
        .find(|&n| entra(n) && exacto(n))
        .or_else(|| (quiere >= 2 && entra(2)).then_some(2))
        .unwrap_or(1)
}

/// Recta por mínimos cuadrados de las llegadas contra su paso: (llegada en el paso 0,
/// intervalo). `None` si no tiene sentido (menos de 10 fps o más de 333).
fn recta(m: &VecDeque<(f64, f64)>) -> Option<(f64, f64)> {
    if m.len() < 2 {
        return None;
    }
    let n = m.len() as f64;
    let mx = m.iter().map(|p| p.0).sum::<f64>() / n;
    let my = m.iter().map(|p| p.1).sum::<f64>() / n;
    let (mut sxy, mut sxx) = (0.0, 0.0);
    for (x, y) in m {
        sxy += (x - mx) * (y - my);
        sxx += (x - mx) * (x - mx);
    }
    let b = sxy / sxx;
    (b.is_finite() && b > 0.003 && b < CORTE).then_some((my - b * mx, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lleva un compás con llegadas de la capturadora a 60 Hz (cada `T`), de las que solo son
    /// distintas las de `distintas` (índices). Devuelve las horas a las que se mostrarían los
    /// reales (ms desde el primero) con `n` imágenes por tramo y las intermedias.
    fn correr(
        llegadas: &[f64],
        distintas: &[usize],
        n: u32,
        demora: f64,
    ) -> (Vec<f64>, Vec<Vec<f64>>) {
        let t0 = Instant::now();
        let ms = |x: f64| t0 + Duration::from_secs_f64(x / 1000.0);
        let mut c = Compas::default();
        let (mut reales, mut inter) = (Vec::new(), Vec::new());
        for (i, &x) in llegadas.iter().enumerate() {
            c.fotograma(ms(x));
            if !distintas.contains(&i) {
                continue;
            }
            c.reparar(ms(x));
            match c.horario(ms(x + demora), n) {
                Plan::Ya => reales.push(x + demora),
                Plan::Horas { intermedias, real } => {
                    let a_ms = |t: Instant| t.duration_since(t0).as_secs_f64() * 1000.0;
                    reales.push(a_ms(real));
                    inter.push(intermedias.into_iter().map(a_ms).collect());
                }
            }
        }
        (reales, inter)
    }

    fn intervalos(v: &[f64]) -> Vec<f64> {
        v.windows(2).map(|w| w[1] - w[0]).collect()
    }

    /// 30 fps por una capturadora de 60 que entrega 17/50 ms (lo medido): los reales salen
    /// parejos a 33,3 ms (±1 ms) en vez de 17/50.
    #[test]
    fn treinta_desparejos_salen_parejos() {
        let t = 1000.0 / 60.0;
        let llegadas: Vec<f64> = (0..240).map(|i| i as f64 * t).collect();
        // Distintas: 0, 1, 4, 5, 8, 9… (pares pegados: 17 ms y luego 50 ms).
        let distintas: Vec<usize> = (0..240).filter(|i| i % 4 < 2).collect();
        let (reales, inter) = correr(&llegadas, &distintas, 2, 0.5);
        let iv = intervalos(&reales[40..]);
        for d in &iv {
            assert!((d - 33.33).abs() < 1.5, "{d:.2} en {iv:?}");
        }
        // La intermedia, en la mitad.
        for (k, i) in inter.iter().enumerate().skip(40) {
            let mitad = (reales[k] + reales[k + 1]) / 2.0;
            assert!((i[0] - mitad).abs() < 1.0, "{} vs {mitad}", i[0]);
        }
    }

    /// Con ruido del USB (±2 ms) a 60 fps reales, también parejos.
    #[test]
    fn sesenta_con_ruido() {
        let t = 1000.0 / 60.0;
        let ruido = [0.0, 1.7, -1.3, 2.0, -0.4, 0.9, -1.9, 0.3];
        let llegadas: Vec<f64> = (0..240)
            .map(|i| i as f64 * t + ruido[i % ruido.len()])
            .collect();
        let todas: Vec<usize> = (0..240).collect();
        let (reales, _) = correr(&llegadas, &todas, 2, 0.5);
        for d in intervalos(&reales[40..]) {
            assert!((d - t).abs() < 1.0, "{d:.2}");
        }
    }

    /// Ninguna imagen se muestra antes de que llegue su fotograma y esté hecha.
    #[test]
    fn nunca_antes_de_tiempo() {
        let t = 1000.0 / 60.0;
        let llegadas: Vec<f64> = (0..240).map(|i| i as f64 * t).collect();
        let distintas: Vec<usize> = (0..240).filter(|i| i % 4 < 2).collect();
        for n in 1..=4 {
            let (_, inter) = correr(&llegadas, &distintas, n, 1.0);
            for (k, i) in inter.iter().enumerate() {
                // La primera de cada tramo, después de la llegada del real de ese tramo.
                let llego = llegadas[distintas[k + 1]];
                if let Some(&p) = i.first() {
                    assert!(p >= llego + 1.0 + MARGEN * 1000.0 - 0.01, "n={n}: {p} < {llego}");
                }
            }
        }
    }

    /// ×4: tres intermedias a 1/4, 2/4 y 3/4 del tramo.
    #[test]
    fn por_cuatro_repartidas() {
        let t = 1000.0 / 60.0;
        let llegadas: Vec<f64> = (0..240).map(|i| i as f64 * t).collect();
        let distintas: Vec<usize> = (0..240).step_by(2).collect();
        let (reales, inter) = correr(&llegadas, &distintas, 4, 0.5);
        for (k, i) in inter.iter().enumerate().skip(20) {
            assert_eq!(i.len(), 3);
            let (a, b) = (reales[k], reales[k + 1]);
            for (j, x) in i.iter().enumerate() {
                let esperada = a + (b - a) * (j + 1) as f64 / 4.0;
                assert!((x - esperada).abs() < 0.01, "{x} vs {esperada}");
            }
        }
    }

    /// Un tirón del juego (un fotograma 67 ms tarde) no rompe el compás: se sigue y se vuelve
    /// a reparar enseguida.
    #[test]
    fn tiron_y_vuelta() {
        let t = 1000.0 / 60.0;
        let llegadas: Vec<f64> = (0..300).map(|i| i as f64 * t).collect();
        let mut distintas: Vec<usize> = (0..300).step_by(2).collect();
        distintas.retain(|&i| i != 120);
        let mut c = Compas::default();
        let t0 = Instant::now();
        for (i, &x) in llegadas.iter().enumerate() {
            let a = t0 + Duration::from_secs_f64(x / 1000.0);
            c.fotograma(a);
            if distintas.contains(&i) {
                assert!(c.reparar(a).is_some() || i == 0);
                c.horario(a, 2);
            }
        }
        let fps = c.fps().unwrap();
        assert!((fps - 30.0).abs() < 0.5, "{fps}");
        assert!(c.reparados > 120, "{}", c.reparados);
    }

    /// Uno que se procesa tarde (el visor se trabó 300 ms) se muestra ya y no deja el retraso
    /// alto: el siguiente a tiempo vuelve al de antes.
    #[test]
    fn atrasado_no_deja_retraso() {
        let mut c = Compas::default();
        let t0 = Instant::now();
        let ms = |x: f64| t0 + Duration::from_secs_f64(x / 1000.0);
        let t = 1000.0 / 60.0;
        let mut antes = Duration::ZERO;
        for i in 0..60 {
            let x = i as f64 * t;
            c.fotograma(ms(x));
            c.reparar(ms(x));
            // Los del 30 al 47 se procesan todos a los 805 ms (de a montones).
            let ya = if (30..48).contains(&i) { 805.0 } else { x + 1.0 };
            let plan = c.horario(ms(ya), 2);
            if i == 29 {
                antes = c.retraso();
            }
            if (31..48).contains(&i) {
                assert_eq!(plan, Plan::Ya, "{i}");
            }
        }
        let despues = c.retraso();
        assert!(despues < antes + Duration::from_millis(2), "{antes:?} → {despues:?}");
    }

    /// Sin señal 200 ms: corte (el real ya, sin intermedias).
    #[test]
    fn corte_largo() {
        let mut c = Compas::default();
        let t0 = Instant::now();
        let ms = |x: u64| t0 + Duration::from_millis(x);
        for i in 0..10 {
            c.fotograma(ms(i * 33));
            c.reparar(ms(i * 33));
            c.horario(ms(i * 33), 2);
        }
        assert!(c.reparar(ms(9 * 33 + 200)).is_none());
        assert_eq!(c.horario(ms(9 * 33 + 200), 2), Plan::Ya);
    }

    /// La estimación de fps es firme desde el principio (antes, una ráfaga del USB daba 125 fps
    /// un instante y la fluidez se apagaba).
    #[test]
    fn fps_firme_con_rafaga() {
        let mut c = Compas::default();
        let t0 = Instant::now();
        let mut x = 0.0;
        for i in 0..20 {
            // Una ráfaga: dos distintos con 8 ms y luego 58.
            x += if i == 8 { 8.0 } else if i == 9 { 58.0 } else { 33.33 };
            let a = t0 + Duration::from_secs_f64(x / 1000.0);
            c.fotograma(a);
            c.reparar(a);
            c.horario(a, 2);
            if i >= 9 {
                let fps = c.fps().unwrap();
                assert!((25.0..36.0).contains(&fps), "{i}: {fps}");
            }
        }
    }

    #[test]
    fn multiplicador_segun_el_monitor() {
        // Su caso: FreeSync en 165 Hz. 30 fps → ×4 (120); 60 fps → ×2 (120).
        assert_eq!(multiplicador(0, 5, Some(30.0), Some(165), true), 4);
        assert_eq!(multiplicador(0, 5, Some(60.0), Some(165), true), 2);
        // FRC solo da ×2.
        assert_eq!(multiplicador(0, 2, Some(30.0), Some(165), true), 2);
        // Hz fijos: múltiplo exacto si hay; si no, ×2.
        assert_eq!(multiplicador(0, 5, Some(30.0), Some(120), false), 4);
        assert_eq!(multiplicador(0, 5, Some(60.0), Some(120), false), 2);
        assert_eq!(multiplicador(0, 5, Some(30.0), Some(165), false), 2);
        // Sin Hz de sobra: solo el real.
        assert_eq!(multiplicador(0, 5, Some(60.0), Some(60), false), 1);
        assert_eq!(multiplicador(0, 2, Some(60.0), Some(100), false), 1);
        // Lo pedido se baja hasta que entre.
        assert_eq!(multiplicador(4, 5, Some(60.0), Some(165), false), 2);
        assert_eq!(multiplicador(3, 5, Some(30.0), Some(165), false), 3);
        assert_eq!(multiplicador(4, 2, Some(30.0), Some(165), true), 2);
        // Sin datos: ×2 como mucho.
        assert_eq!(multiplicador(0, 5, None, Some(165), true), 2);
        assert_eq!(multiplicador(0, 5, Some(30.0), None, false), 2);
        assert_eq!(multiplicador(0, 1, None, None, false), 1);
        assert_eq!(multiplicador_de_clave("auto"), 0);
        assert_eq!(multiplicador_de_clave("3"), 3);
        assert_eq!(multiplicador_de_clave("9"), 0);
        assert_eq!(Cadencia::de_clave("30"), Cadencia::Treinta);
        assert_eq!(Cadencia::de_clave(""), Cadencia::Auto);
    }

    #[test]
    fn recta_con_un_paso_saltado() {
        let m: VecDeque<(f64, f64)> = [0, 1, 2, 4, 5, 6]
            .iter()
            .map(|&i| (f64::from(i), 0.5 + f64::from(i) * 0.025))
            .collect();
        let (a, b) = recta(&m).unwrap();
        assert!((a - 0.5).abs() < 1e-9 && (b - 0.025).abs() < 1e-9);
    }

    /// El juego pasa de 30 a 60 fps (y vuelve): la recta vieja no se queda pegada (antes los
    /// intervalos salían 29,5/2,5 ms y el retraso, en 34 ms, dejaba atrás la cola).
    #[test]
    fn de_treinta_a_sesenta_y_vuelta() {
        let t = 1000.0 / 60.0;
        let llegadas: Vec<f64> = (0..400).map(|i| i as f64 * t).collect();
        // 30 fps hasta el 120, 60 hasta el 280 y otra vez 30.
        let distintas: Vec<usize> = (0..400)
            .filter(|&i| (120..280).contains(&i) || i % 2 == 0)
            .collect();
        let (reales, _) = correr(&llegadas, &distintas, 2, 0.5);
        let k60 = distintas.iter().position(|&i| i == 121).unwrap();
        let k30 = distintas.iter().position(|&i| i == 280).unwrap();
        // A los 12 de cambiar, parejos a 16,7 ms; y a 33,3 al volver.
        for d in intervalos(&reales[k60 + 12..k30]) {
            assert!((d - t).abs() < 1.5, "a 60: {d:.2}");
        }
        for d in intervalos(&reales[k30 + 12..]) {
            assert!((d - 2.0 * t).abs() < 1.5, "a 30: {d:.2}");
        }
        // El retraso no se queda en el de 30: a 60, menos de un intervalo y medio.
        let mut c = Compas::default();
        let t0 = Instant::now();
        let ms = |x: f64| t0 + Duration::from_secs_f64(x / 1000.0);
        for &i in &distintas[..k30] {
            c.fotograma(ms(llegadas[i]));
            c.reparar(ms(llegadas[i]));
            c.horario(ms(llegadas[i] + 0.5), 2);
        }
        let r = c.retraso().as_secs_f64() * 1000.0;
        assert!(r < 1.5 * t, "retraso {r:.1} ms");
    }
}
