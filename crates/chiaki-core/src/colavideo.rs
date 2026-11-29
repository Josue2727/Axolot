//! Extra (plus): los paquetes de video se ordenan por cuadro, no por número de paquete.
//!
//! El receptor de video (`VideoReceiver` y `FrameProcessor`) pone cada unidad en su lugar por
//! `unit_index`: dentro de un cuadro el orden no importa. Lo único que importa es no pasarle un
//! paquete del cuadro siguiente mientras el actual todavía se puede completar: al ver un cuadro
//! nuevo cierra el anterior, y lo que llegue tarde de él se descarta.
//!
//! La cola de chiaki-ng (por número de paquete, 64 lugares, chiaki-ng #741) frenaba todo hasta
//! 16 ms ante cualquier paquete que faltara, aunque el FEC ya pudiera rearmar el cuadro: con
//! cada pérdida el cuadro llegaba un cuadro tarde (el simulador de `examples/simular_red.rs`
//! lo mide). Y con jitter un cuadro clave, de cientos de paquetes, se desordena más de 64
//! lugares: la cola tiraba paquetes que llegaban un momento después, el cuadro clave no se
//! armaba nunca y la imagen quedaba congelada.
//!
//! Aquí:
//! - un paquete del cuadro actual pasa enseguida, venga en el orden que venga;
//! - la última unidad del cuadro espera a que el cuadro se pueda armar (con ella el receptor
//!   cierra el cuadro aunque le falten partes);
//! - los paquetes de los cuadros siguientes esperan a que el actual esté listo (tiene tantas
//!   unidades como unidades fuente: el FEC completa el resto) o a que pase el tiempo de espera;
//! - lo que llega de un cuadro ya cerrado se descarta, como lo haría el receptor.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use crate::seqnum::{seq_num_16_gt, seq_num_16_lt};
use crate::takion::AVPacket;

/// Tope de paquetes guardados de cuadros siguientes (unos cuatro cuadros clave enteros).
const TOPE_GUARDADOS: usize = 1024;

/// Contadores de la cola, desde que empezó la sesión. Los escribe el hilo que recibe; se leen
/// desde cualquier hilo con [`ContadoresVideo::leer`].
#[derive(Debug, Default)]
pub struct ContadoresVideo {
    paquetes: AtomicU64,
    tardios: AtomicU64,
    duplicados: AtomicU64,
    desordenados: AtomicU64,
    esperas: AtomicU64,
    esperas_vencidas: AtomicU64,
    cuadros_sin_paquetes: AtomicU64,
    jitter_us: AtomicU64,
}

/// Foto de [`ContadoresVideo`].
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct EstadisticasVideo {
    /// Paquetes de video que llegaron.
    pub paquetes: u64,
    /// Llegaron cuando su cuadro ya estaba cerrado (se descartan).
    pub tardios: u64,
    /// Repetidos (la misma unidad dos veces).
    pub duplicados: u64,
    /// Llegaron después de uno posterior y se usaron igual.
    pub desordenados: u64,
    /// Veces que un cuadro siguiente tuvo que esperar al actual.
    pub esperas: u64,
    /// Esperas que se cumplieron sin que el cuadro se completara.
    pub esperas_vencidas: u64,
    /// Cuadros de los que no llegó ningún paquete antes de seguir.
    pub cuadros_sin_paquetes: u64,
    /// Jitter entre cuadros: desvío medio del tiempo entre el primer paquete de un cuadro y el
    /// del siguiente, en µs.
    pub jitter_us: u64,
}

impl ContadoresVideo {
    pub fn leer(&self) -> EstadisticasVideo {
        let l = |a: &AtomicU64| a.load(Ordering::Relaxed);
        EstadisticasVideo {
            paquetes: l(&self.paquetes),
            tardios: l(&self.tardios),
            duplicados: l(&self.duplicados),
            desordenados: l(&self.desordenados),
            esperas: l(&self.esperas),
            esperas_vencidas: l(&self.esperas_vencidas),
            cuadros_sin_paquetes: l(&self.cuadros_sin_paquetes),
            jitter_us: l(&self.jitter_us),
        }
    }

    fn sumar(a: &AtomicU64, n: u64) {
        a.fetch_add(n, Ordering::Relaxed);
    }
}

/// El cuadro que se está entregando.
struct Actual {
    cuadro: u16,
    total: u16,
    fuente: u16,
    entregadas: u16,
    /// Unidades vistas (bits por `unit_index`).
    vistas: Vec<u64>,
    /// La última unidad, guardada hasta que el cuadro se pueda armar.
    ultima: Option<AVPacket>,
}

impl Actual {
    fn de(p: &AVPacket) -> Actual {
        let total = p.units_in_frame_total.max(1);
        Actual {
            cuadro: p.frame_index,
            total,
            fuente: total.saturating_sub(p.units_in_frame_fec).max(1),
            entregadas: 0,
            vistas: vec![0; (total as usize).div_ceil(64)],
            ultima: None,
        }
    }

    /// Marca la unidad como vista; `false` si ya estaba.
    fn marcar(&mut self, unidad: u16) -> bool {
        let (i, b) = (unidad as usize / 64, 1u64 << (unidad % 64));
        match self.vistas.get_mut(i) {
            Some(w) if *w & b != 0 => false,
            Some(w) => {
                *w |= b;
                true
            }
            // Fuera de rango: que lo descarte el receptor, como siempre.
            None => true,
        }
    }

    /// Con esto el receptor ya puede armar el cuadro (con FEC si hace falta), o no va a llegar
    /// nada más de él.
    fn listo(&self) -> bool {
        self.entregadas >= self.fuente || self.entregadas >= self.total
    }
}

/// Cola de video por cuadros. Vive en el hilo que recibe (sin locks).
pub(crate) struct ColaVideo {
    actual: Option<Actual>,
    /// Paquetes de cuadros siguientes al actual.
    guardados: Vec<AVPacket>,
    /// Desde cuándo espera un cuadro siguiente (µs, 0 = no espera).
    espera_desde_us: u64,
    espera_us: u64,
    /// Para «desordenados»: el número de paquete más alto entregado.
    mayor_indice: Option<u16>,
    /// Para el jitter: el cuadro más nuevo visto y cuándo llegó su primer paquete.
    mayor_cuadro: Option<u16>,
    ultimo_inicio_us: u64,
    intervalo_medio_us: f64,
    jitter_us: f64,
    contadores: Arc<ContadoresVideo>,
}

impl ColaVideo {
    pub fn new(espera_us: u32, contadores: Arc<ContadoresVideo>) -> ColaVideo {
        ColaVideo {
            actual: None,
            guardados: Vec::new(),
            espera_desde_us: 0,
            espera_us: espera_us as u64,
            mayor_indice: None,
            mayor_cuadro: None,
            ultimo_inicio_us: 0,
            intervalo_medio_us: 0.0,
            jitter_us: 0.0,
            contadores,
        }
    }

    /// Llegó un paquete de video. `entregar` recibe los que ya pueden pasar al receptor.
    pub fn llega(&mut self, p: AVPacket, ahora_us: u64, entregar: &mut dyn FnMut(AVPacket)) {
        ContadoresVideo::sumar(&self.contadores.paquetes, 1);
        self.anotar_cuadro(p.frame_index, ahora_us);
        let Some(a) = &self.actual else {
            self.actual = Some(Actual::de(&p));
            self.del_actual(p, entregar);
            return;
        };
        if p.frame_index == a.cuadro {
            self.del_actual(p, entregar);
        } else if seq_num_16_lt(p.frame_index, a.cuadro) {
            ContadoresVideo::sumar(&self.contadores.tardios, 1);
            return;
        } else {
            self.guardados.push(p);
            if self.guardados.len() > TOPE_GUARDADOS {
                self.forzar(entregar);
            }
        }
        self.seguir(ahora_us, entregar);
    }

    /// Si se cumplió la espera, deja el cuadro actual como esté y sigue con el próximo.
    pub fn revisar(&mut self, ahora_us: u64, entregar: &mut dyn FnMut(AVPacket)) {
        if self.espera_desde_us != 0 && ahora_us.saturating_sub(self.espera_desde_us) >= self.espera_us {
            self.forzar(entregar);
            self.seguir(ahora_us, entregar);
        }
    }

    /// Milisegundos hasta que haya que llamar a [`revisar`](Self::revisar); `u64::MAX` = nada
    /// que esperar.
    pub fn proxima_ms(&self, ahora_us: u64) -> u64 {
        if self.espera_desde_us == 0 {
            return u64::MAX;
        }
        let fin = self.espera_desde_us + self.espera_us;
        fin.saturating_sub(ahora_us).div_ceil(1000)
    }

    fn del_actual(&mut self, p: AVPacket, entregar: &mut dyn FnMut(AVPacket)) {
        let Some(a) = self.actual.as_mut() else {
            return;
        };
        if !a.marcar(p.unit_index) {
            ContadoresVideo::sumar(&self.contadores.duplicados, 1);
            return;
        }
        if p.unit_index.wrapping_add(1) == a.total && a.entregadas + 1 < a.fuente {
            a.ultima = Some(p);
            return;
        }
        a.entregadas += 1;
        let ultima = if a.ultima.is_some() && a.entregadas + 1 >= a.fuente {
            a.entregadas += 1;
            a.ultima.take()
        } else {
            None
        };
        self.entregar(p, entregar);
        if let Some(u) = ultima {
            self.entregar(u, entregar);
        }
    }

    fn entregar(&mut self, p: AVPacket, entregar: &mut dyn FnMut(AVPacket)) {
        match self.mayor_indice {
            Some(m) if seq_num_16_lt(p.packet_index, m) => {
                ContadoresVideo::sumar(&self.contadores.desordenados, 1);
            }
            _ => self.mayor_indice = Some(p.packet_index),
        }
        entregar(p);
    }

    /// El cuadro guardado más cercano al actual.
    fn proximo_guardado(&self) -> Option<u16> {
        let base = self.actual.as_ref()?.cuadro;
        self.guardados
            .iter()
            .map(|p| p.frame_index)
            .min_by_key(|c| c.wrapping_sub(base))
    }

    /// Pasa al cuadro siguiente mientras se pueda; si no, empieza a esperar.
    fn seguir(&mut self, ahora_us: u64, entregar: &mut dyn FnMut(AVPacket)) {
        loop {
            let (Some(a), Some(proximo)) = (&self.actual, self.proximo_guardado()) else {
                self.espera_desde_us = 0;
                return;
            };
            if a.listo() && proximo == a.cuadro.wrapping_add(1) {
                self.pasar_a(proximo, entregar);
                continue;
            }
            if self.espera_desde_us == 0 {
                self.espera_desde_us = ahora_us.max(1);
                ContadoresVideo::sumar(&self.contadores.esperas, 1);
            }
            return;
        }
    }

    /// Se acabó la espera (o no hay más lugar): el cuadro actual queda como esté.
    fn forzar(&mut self, entregar: &mut dyn FnMut(AVPacket)) {
        let Some(proximo) = self.proximo_guardado() else {
            return;
        };
        ContadoresVideo::sumar(&self.contadores.esperas_vencidas, 1);
        if let Some(a) = self.actual.as_mut() {
            let sin_paquetes = proximo.wrapping_sub(a.cuadro).saturating_sub(1);
            ContadoresVideo::sumar(&self.contadores.cuadros_sin_paquetes, sin_paquetes as u64);
            // La última unidad cierra el cuadro incompleto, como cuando llegaba en orden.
            if let Some(u) = a.ultima.take() {
                a.entregadas += 1;
                self.entregar(u, entregar);
            }
        }
        self.pasar_a(proximo, entregar);
    }

    fn pasar_a(&mut self, cuadro: u16, entregar: &mut dyn FnMut(AVPacket)) {
        let (mut de_ese, resto): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.guardados).into_iter().partition(|p| p.frame_index == cuadro);
        self.guardados = resto;
        self.espera_desde_us = 0;
        de_ese.sort_by_key(|p| p.unit_index);
        let Some(primero) = de_ese.first() else {
            return;
        };
        self.actual = Some(Actual::de(primero));
        for p in de_ese {
            self.del_actual(p, entregar);
        }
    }

    /// Jitter entre cuadros, con el primer paquete que llega de cada cuadro nuevo.
    fn anotar_cuadro(&mut self, cuadro: u16, ahora_us: u64) {
        let pasos = match self.mayor_cuadro {
            Some(m) if !seq_num_16_gt(cuadro, m) => return,
            Some(m) => cuadro.wrapping_sub(m) as u64,
            None => 0,
        };
        self.mayor_cuadro = Some(cuadro);
        let antes = std::mem::replace(&mut self.ultimo_inicio_us, ahora_us);
        if antes == 0 || pasos == 0 {
            return;
        }
        let d = ahora_us.saturating_sub(antes) as f64 / pasos as f64;
        if d > 1_000_000.0 {
            return; // una pausa, no jitter
        }
        if self.intervalo_medio_us == 0.0 {
            self.intervalo_medio_us = d;
            return;
        }
        self.intervalo_medio_us += (d - self.intervalo_medio_us) / 16.0;
        self.jitter_us += ((d - self.intervalo_medio_us).abs() - self.jitter_us) / 16.0;
        self.contadores.jitter_us.store(self.jitter_us as u64, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Paquete `unidad` del cuadro `cuadro` (con `fuente` + `fec` unidades), índice global
    /// `indice`.
    fn paquete(indice: u16, cuadro: u16, unidad: u16, fuente: u16, fec: u16) -> AVPacket {
        AVPacket {
            packet_index: indice,
            frame_index: cuadro,
            is_video: true,
            unit_index: unidad,
            units_in_frame_total: fuente + fec,
            units_in_frame_fec: fec,
            ..Default::default()
        }
    }

    /// Los paquetes de `n` cuadros de 4+1 unidades, a partir del cuadro `desde`.
    fn cuadros(desde: u16, n: u16) -> Vec<AVPacket> {
        let mut v = Vec::new();
        let mut indice = desde.wrapping_mul(5);
        for c in 0..n {
            for u in 0..5 {
                v.push(paquete(indice, desde.wrapping_add(c), u, 4, 1));
                indice = indice.wrapping_add(1);
            }
        }
        v
    }

    struct Prueba {
        cola: ColaVideo,
        salida: Vec<(u16, u16)>,
        contadores: Arc<ContadoresVideo>,
    }

    impl Prueba {
        fn new() -> Prueba {
            let contadores = Arc::new(ContadoresVideo::default());
            Prueba {
                cola: ColaVideo::new(16_000, Arc::clone(&contadores)),
                salida: Vec::new(),
                contadores,
            }
        }

        fn llega(&mut self, p: AVPacket, ahora_us: u64) {
            let salida = &mut self.salida;
            self.cola.llega(p, ahora_us, &mut |p| salida.push((p.frame_index, p.unit_index)));
        }

        fn revisar(&mut self, ahora_us: u64) {
            let salida = &mut self.salida;
            self.cola.revisar(ahora_us, &mut |p| salida.push((p.frame_index, p.unit_index)));
        }

        fn stats(&self) -> EstadisticasVideo {
            self.contadores.leer()
        }
    }

    #[test]
    fn en_orden_pasa_todo_enseguida() {
        let mut t = Prueba::new();
        for (i, p) in cuadros(1, 3).into_iter().enumerate() {
            t.llega(p, 1000 + i as u64);
        }
        assert_eq!(t.salida.len(), 15);
        assert_eq!(t.cola.proxima_ms(2000), u64::MAX);
        let s = t.stats();
        assert_eq!((s.paquetes, s.esperas, s.desordenados, s.tardios), (15, 0, 0, 0));
    }

    #[test]
    fn desordenado_dentro_del_cuadro_no_espera() {
        let mut t = Prueba::new();
        let v = cuadros(1, 2);
        for i in [0, 2, 1, 3, 4, 5, 7, 6, 8, 9] {
            t.llega(v[i].clone(), 1000);
        }
        assert_eq!(t.salida.len(), 10);
        assert_eq!(t.stats().esperas, 0);
        assert_eq!(t.stats().desordenados, 2);
    }

    #[test]
    fn la_ultima_unidad_espera_a_que_el_cuadro_se_pueda_armar() {
        let mut t = Prueba::new();
        let v = cuadros(1, 1);
        t.llega(v[4].clone(), 0); // la de FEC, la última, llega primero
        assert!(t.salida.is_empty());
        t.llega(v[0].clone(), 0);
        t.llega(v[1].clone(), 0);
        assert_eq!(t.salida, [(1, 0), (1, 1)]);
        t.llega(v[2].clone(), 0); // con 3 de 4 fuente, la última completa el cuadro
        assert_eq!(t.salida, [(1, 0), (1, 1), (1, 2), (1, 4)]);
    }

    #[test]
    fn con_una_perdida_que_cubre_el_fec_el_cuadro_siguiente_no_espera() {
        let mut t = Prueba::new();
        let v = cuadros(1, 2);
        for (i, p) in v.into_iter().enumerate() {
            if i != 1 {
                t.llega(p, 1000);
            }
        }
        assert_eq!(t.salida.len(), 9);
        assert_eq!(t.stats().esperas, 0);
    }

    #[test]
    fn un_cuadro_que_no_se_puede_armar_espera_y_despues_sigue() {
        let mut t = Prueba::new();
        let v = cuadros(1, 2);
        for (i, p) in v.iter().enumerate() {
            if i != 1 && i != 2 {
                t.llega(p.clone(), 1000);
            }
        }
        // Del cuadro 1 llegaron 0 y 3; la última (4) queda guardada; el 2 espera.
        assert_eq!(t.salida, [(1, 0), (1, 3)]);
        assert_eq!(t.cola.proxima_ms(1000), 16);
        t.revisar(10_000);
        assert_eq!(t.salida.len(), 2);
        // Llega tarde la 2: con ella y la de FEC el cuadro se arma, y sigue el 2 sin esperar más.
        t.llega(v[2].clone(), 12_000);
        assert_eq!(
            t.salida,
            [(1, 0), (1, 3), (1, 2), (1, 4), (2, 0), (2, 1), (2, 2), (2, 3), (2, 4)]
        );
        let s = t.stats();
        assert_eq!((s.esperas, s.esperas_vencidas, s.desordenados), (1, 0, 1));
        // Lo que llega del cuadro 1 ya cerrado se descarta.
        t.llega(v[1].clone(), 13_000);
        assert_eq!(t.stats().tardios, 1);
        assert_eq!(t.salida.len(), 9);

        // Si no llega nada más, a los 16 ms el cuadro queda como esté y sigue el próximo.
        let mut t = Prueba::new();
        for (i, p) in v.iter().enumerate() {
            if i != 1 && i != 2 {
                t.llega(p.clone(), 1000);
            }
        }
        t.revisar(16_999);
        assert_eq!(t.salida.len(), 2);
        t.revisar(17_000);
        assert_eq!(&t.salida[2..], [(1, 4), (2, 0), (2, 1), (2, 2), (2, 3), (2, 4)]);
        let s = t.stats();
        assert_eq!((s.esperas, s.esperas_vencidas, s.cuadros_sin_paquetes), (1, 1, 0));
        assert_eq!(t.cola.proxima_ms(17_000), u64::MAX);
    }

    #[test]
    fn el_cuadro_que_falta_entero_tambien_se_espera() {
        let mut t = Prueba::new();
        let v = cuadros(1, 3);
        for p in v[..5].iter().chain(&v[10..]) {
            t.llega(p.clone(), 1000);
        }
        assert_eq!(t.salida.len(), 5);
        // Llega el cuadro 2 tarde: pasa, y detrás el 3 apenas el 2 se puede armar (con sus 4
        // unidades fuente). Su unidad de FEC, que llega después, ya no hace falta.
        for p in &v[5..10] {
            t.llega(p.clone(), 5000);
        }
        assert_eq!(t.salida.len(), 14);
        let orden: Vec<u16> = t.salida.iter().map(|s| s.0).collect();
        assert!(orden.windows(2).all(|w| w[0] <= w[1]), "{orden:?}");
        let s = t.stats();
        assert_eq!((s.esperas_vencidas, s.tardios), (0, 1));

        // Si el cuadro no llega nunca, se salta después de la espera.
        let mut t = Prueba::new();
        for p in v[..5].iter().chain(&v[10..]) {
            t.llega(p.clone(), 1000);
        }
        t.revisar(17_000);
        assert_eq!(t.salida.len(), 10);
        assert_eq!(t.stats().cuadros_sin_paquetes, 1);
    }

    #[test]
    fn el_numero_de_cuadro_da_la_vuelta() {
        let mut t = Prueba::new();
        for p in cuadros(65534, 4) {
            t.llega(p, 1000);
        }
        assert_eq!(t.salida.len(), 20);
        assert_eq!(t.salida[19], (1, 4));
        assert_eq!(t.stats().esperas, 0);
    }

    #[test]
    fn repetidos_y_tope() {
        let mut t = Prueba::new();
        let v = cuadros(1, 1);
        t.llega(v[0].clone(), 0);
        t.llega(v[0].clone(), 0);
        assert_eq!(t.salida.len(), 1);
        assert_eq!(t.stats().duplicados, 1);
        // El cuadro 1 no se completa y llegan muchísimos paquetes de los siguientes: no se
        // guardan sin fin.
        let mut indice = 10u16;
        for c in 2..300u16 {
            for u in 0..5 {
                t.llega(paquete(indice, c, u, 4, 1), 0);
                indice = indice.wrapping_add(1);
            }
        }
        assert!(t.cola.guardados.len() <= TOPE_GUARDADOS);
        assert!(t.stats().esperas_vencidas >= 1);
    }

    #[test]
    fn jitter_entre_cuadros() {
        let mut t = Prueba::new();
        // Cuadros cada 16,7 ms, uno sí y uno no 2 ms tarde.
        let mut ahora = 0u64;
        for (n, p) in cuadros(1, 60).into_iter().enumerate() {
            if n % 5 == 0 {
                let c = (n / 5) as u64;
                ahora = c * 16_667 + if c % 2 == 1 { 2000 } else { 0 };
            }
            t.llega(p, ahora);
        }
        let j = t.stats().jitter_us;
        assert!((1500..2500).contains(&j), "{j}");
    }
}
