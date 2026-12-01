// SPDX-License-Identifier: AGPL-3.0-only
//! Extra: el hilo que manda el estado del mando a la consola cada 4 ms, como chiaki-ng
//! (`UPDATE_INTERVAL_MS`, y `SendFeedbackState` con cada cambio). Antes salía en el tick de la
//! interfaz: unos 12 ms en un monitor de 165 Hz y 16,7 en uno de 60, con 8 ms como mínimo entre
//! dos envíos.
//!
//! La interfaz publica en cada tick lo que solo sabe ella ([`Entrada`]: foco, panel, teclado,
//! pulso del menú rápido…) y hace un paso en el momento (el teclado sale en el mismo tick que
//! antes). El hilo lee los mandos cada [`INTERVALO`], arma el estado igual que lo armaba la
//! interfaz y lo manda solo si cambió. El envío periódico (cada 200 ms) y el historial de botones
//! siguen en el `FeedbackSender` de chiaki-core, como en chiaki-ng.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use chiaki_core::controller::ControllerState;

use crate::gamepad::UPDATE_INTERVAL_MS;

/// Cada cuánto el hilo lee los mandos y manda el estado si cambió (`UPDATE_INTERVAL_MS` de
/// chiaki-ng). `std::thread::sleep` usa en Windows el temporizador de alta resolución.
pub const INTERVALO: Duration = Duration::from_millis(UPDATE_INTERVAL_MS);
/// Mínimo entre dos envíos, salvo el estado neutro al abrir el panel (como antes, que eran 8 ms).
pub const MINIMO_ENTRE_ENVIOS: Duration = INTERVALO;
/// Si la interfaz deja de publicar (ventana minimizada, interfaz trabada), el hilo no manda nada
/// nuevo: antes, sin tick de la interfaz, no salía nada.
pub const VIGENCIA: Duration = Duration::from_millis(250);

/// De dónde salen los mandos: lo que leen con su asignación y la zona muerta `zona` (la de cada
/// mando si tiene una propia).
pub trait Mandos: Send + Sync + 'static {
    fn asignado(&self, zona: u8) -> ControllerState;
}

/// La sesión con la consola.
pub trait Consola: Send + Sync + 'static {
    /// `false` cuando la sesión se está cerrando: no se manda nada más.
    fn activa(&self) -> bool;
    fn enviar(&self, estado: &ControllerState);
}

/// Lo que publica la interfaz en cada tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Entrada {
    /// Ventana activa o «Control en segundo plano»: si no, de los mandos no llega nada.
    pub mandos_activos: bool,
    /// Zona muerta general (Ajustes › Control).
    pub zona: u8,
    /// Menú rápido abierto: la consola recibe el estado neutro y los botones que siguen
    /// apretados al cerrarlo no llegan hasta soltarlos.
    pub panel_abierto: bool,
    /// «Touchpad touch»: sin él, del panel táctil solo llega el clic.
    pub toques: bool,
    /// Lo que mandan las teclas (`None` sin teclas apretadas o mientras se escribe).
    pub teclado: Option<ControllerState>,
    /// Extra: lo que manda la pantalla táctil (panel táctil y mando en pantalla; `None` sin
    /// dedos). Sin «Touchpad touch», del panel solo llega el clic, como con el mando.
    pub pantalla: Option<ControllerState>,
    /// Extra: lo que manda el mouse como stick (`None` = sin perfil o con el mouse suelto).
    pub raton: Option<ControllerState>,
    /// Pulso pedido desde el menú rápido (botón PS, clic del panel): botones y desde cuándo.
    pub pulso: Option<(u32, Instant)>,
    /// Cuándo se publicó (ver [`VIGENCIA`]).
    pub publicada: Instant,
}

/// Lo que recuerda el envío entre un paso y el siguiente.
#[derive(Debug, Default)]
struct Paso {
    /// Botones con los que se cerró el panel.
    tragados: u32,
    ultimo: Option<ControllerState>,
    ultimo_envio: Option<Instant>,
}

impl Paso {
    /// El estado que hay que mandar ahora, si hay que mandar algo. Es lo que hacía la interfaz en
    /// cada tick (salvo el tope, que era de 8 ms).
    fn dar(&mut self, e: &Entrada, asignado: ControllerState, ahora: Instant) -> Option<ControllerState> {
        if e.panel_abierto {
            self.tragados = asignado.buttons;
            let neutro = ControllerState::default();
            if self.ultimo == Some(neutro) {
                return None;
            }
            self.ultimo = Some(neutro);
            self.ultimo_envio = Some(ahora);
            return Some(neutro);
        }
        let mut mando = asignado;
        if !e.toques {
            crate::sin_toques(&mut mando);
        }
        let mut estados = vec![mando];
        if let Some(mut pantalla) = e.pantalla {
            if !e.toques {
                crate::sin_toques(&mut pantalla);
            }
            estados.push(pantalla);
        }
        if let Some((botones, desde)) = e.pulso {
            if botones != 0 && ahora.saturating_duration_since(desde) < crate::atajos::PULSO {
                estados.push(ControllerState { buttons: botones, ..ControllerState::default() });
            }
        }
        if let Some(teclado) = e.teclado {
            estados.push(teclado);
        }
        if let Some(raton) = e.raton {
            estados.push(raton);
        }
        let mut estado = crate::combine_states(&estados);
        self.tragados &= estado.buttons;
        estado.buttons &= !self.tragados;
        let a_tiempo = self
            .ultimo_envio
            .is_none_or(|t| ahora.saturating_duration_since(t) >= MINIMO_ENTRE_ENVIOS);
        if self.ultimo == Some(estado) || !a_tiempo {
            return None;
        }
        self.ultimo = Some(estado);
        self.ultimo_envio = Some(ahora);
        Some(estado)
    }
}

struct Comun {
    mandos: Arc<dyn Mandos>,
    consola: Arc<dyn Consola>,
    entrada: Mutex<Option<Entrada>>,
    paso: Mutex<Paso>,
    parar: AtomicBool,
}

fn bloquear<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Comun {
    /// Un paso: lee los mandos y manda el estado si cambió. `de_la_interfaz`: lo pide la
    /// interfaz al publicar (no hace falta mirar la vigencia).
    fn paso(&self, ahora: Instant, de_la_interfaz: bool) {
        let Some(e) = *bloquear(&self.entrada) else {
            return;
        };
        if !de_la_interfaz && ahora.saturating_duration_since(e.publicada) > VIGENCIA {
            return;
        }
        if self.parar.load(Ordering::Acquire) || !self.consola.activa() {
            return;
        }
        let asignado = if e.mandos_activos {
            self.mandos.asignado(e.zona)
        } else {
            ControllerState::default()
        };
        // Con el paso bloqueado hasta mandar: el estado de la interfaz y el del hilo salen en orden.
        let mut paso = bloquear(&self.paso);
        if let Some(estado) = paso.dar(&e, asignado, ahora) {
            if !self.parar.load(Ordering::Acquire) {
                self.consola.enviar(&estado);
            }
        }
    }
}

/// El hilo que manda el mando a una sesión. Se para (y se espera al hilo) con [`Self::parar`] o
/// al soltarlo; después no se manda nada más.
pub struct EnvioMando {
    comun: Arc<Comun>,
    hilo: Option<JoinHandle<()>>,
}

impl EnvioMando {
    pub fn iniciar(mandos: Arc<dyn Mandos>, consola: Arc<dyn Consola>) -> Self {
        let comun = Arc::new(Comun {
            mandos,
            consola,
            entrada: Mutex::new(None),
            paso: Mutex::new(Paso::default()),
            parar: AtomicBool::new(false),
        });
        let c = Arc::clone(&comun);
        let hilo = std::thread::Builder::new()
            .name("chiaki-mando-envio".into())
            .spawn(move || {
                let mut siguiente = Instant::now();
                while !c.parar.load(Ordering::Acquire) {
                    c.paso(Instant::now(), false);
                    siguiente += INTERVALO;
                    let ahora = Instant::now();
                    if siguiente > ahora {
                        std::thread::sleep(siguiente - ahora);
                    } else {
                        // Atrasado (PC cargada): sigue desde ahora, sin pasos de golpe.
                        siguiente = ahora;
                    }
                }
            });
        let hilo = match hilo {
            Ok(h) => Some(h),
            Err(e) => {
                // Sin hilo, el estado sale igual en cada tick de la interfaz (`publicar`).
                tracing::warn!("controller send thread could not start: {e}");
                None
            }
        };
        EnvioMando { comun, hilo }
    }

    /// Lo que sabe la interfaz, y un paso en el momento.
    pub fn publicar(&self, entrada: Entrada) {
        *bloquear(&self.comun.entrada) = Some(entrada);
        self.comun.paso(entrada.publicada, true);
    }

    /// Para el hilo y lo espera (como mucho un [`INTERVALO`]).
    pub fn parar(&mut self) {
        self.comun.parar.store(true, Ordering::Release);
        if let Some(hilo) = self.hilo.take() {
            let _ = hilo.join();
        }
    }
}

impl Drop for EnvioMando {
    fn drop(&mut self) {
        self.parar();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chiaki_core::controller::{BUTTON_CROSS, BUTTON_L1, BUTTON_MOON, BUTTON_PS, BUTTON_TOUCHPAD};
    use std::sync::atomic::AtomicUsize;

    // --- El comportamiento, igual que el de antes ---

    /// Lo que hacía la interfaz en cada tick (pages/stream/state.rs, `send_controller_state`,
    /// sin la navegación del panel), copiado tal cual para comparar.
    #[derive(Default)]
    struct Antes {
        panel_tragados: u32,
        last_controller: Option<ControllerState>,
        last_send: Option<Instant>,
    }

    impl Antes {
        fn tick(&mut self, e: &Entrada, asignado: ControllerState, ahora: Instant) -> Option<ControllerState> {
            let asignado = if e.mandos_activos { asignado } else { ControllerState::default() };
            if e.panel_abierto {
                self.panel_tragados = asignado.buttons;
                let neutro = ControllerState::default();
                if self.last_controller != Some(neutro) {
                    self.last_controller = Some(neutro);
                    self.last_send = Some(ahora);
                    return Some(neutro);
                }
                return None;
            }
            let mut states: Vec<ControllerState> = Vec::new();
            let mut mando = asignado;
            if !e.toques {
                crate::sin_toques(&mut mando);
            }
            states.push(mando);
            let pulso = match e.pulso {
                Some((b, desde)) if ahora.duration_since(desde) < crate::atajos::PULSO => b,
                _ => 0,
            };
            if pulso != 0 {
                states.push(ControllerState { buttons: pulso, ..ControllerState::default() });
            }
            if let Some(t) = e.teclado {
                states.push(t);
            }
            let mut state = crate::combine_states(&states);
            self.panel_tragados &= state.buttons;
            state.buttons &= !self.panel_tragados;
            if self.last_controller.as_ref() != Some(&state)
                && self.last_send.is_none_or(|t| ahora.duration_since(t) >= Duration::from_millis(8))
            {
                self.last_send = Some(ahora);
                self.last_controller = Some(state);
                return Some(state);
            }
            None
        }
    }

    fn entrada(t: Instant) -> Entrada {
        Entrada {
            mandos_activos: true,
            zona: 0,
            panel_abierto: false,
            toques: true,
            teclado: None,
            pantalla: None,
            raton: None,
            pulso: None,
            publicada: t,
        }
    }

    fn botones(b: u32) -> ControllerState {
        ControllerState { buttons: b, ..ControllerState::default() }
    }

    fn con_toque(b: u32) -> ControllerState {
        let mut s = botones(b);
        s.touches[0].id = 3;
        s.touches[0].x = 100;
        s.touches[0].y = 200;
        s
    }

    /// Corre la misma secuencia (un paso cada 10 ms: por encima del tope de antes) con lo de
    /// antes y con lo de ahora, y compara lo que se manda.
    fn comparar(pasos: &[(Entrada, ControllerState)]) -> Vec<Option<ControllerState>> {
        let mut antes = Antes::default();
        let mut ahora = Paso::default();
        let mut enviados = Vec::new();
        for (e, asignado) in pasos {
            let t = e.publicada;
            let asignado_hilo = if e.mandos_activos { *asignado } else { ControllerState::default() };
            let a = antes.tick(e, *asignado, t);
            let b = ahora.dar(e, asignado_hilo, t);
            assert_eq!(a, b, "distinto en el paso {}", enviados.len());
            enviados.push(b);
        }
        enviados
    }

    fn secuencia(t0: Instant, n: usize) -> impl Iterator<Item = Instant> {
        (0..n).map(move |i| t0 + Duration::from_millis(10 * i as u64))
    }

    #[test]
    fn igual_que_antes_panel_tactil() {
        let t: Vec<_> = secuencia(Instant::now(), 4).collect();
        let sin_toques = Entrada { toques: false, ..entrada(t[2]) };
        let enviados = comparar(&[
            (entrada(t[0]), con_toque(0)),
            (entrada(t[1]), con_toque(BUTTON_TOUCHPAD)),
            (sin_toques, con_toque(BUTTON_TOUCHPAD)),
            (Entrada { toques: false, ..entrada(t[3]) }, con_toque(BUTTON_TOUCHPAD)),
        ]);
        assert_eq!(enviados[0].unwrap().touches[0].id, 3, "con «Touchpad touch», el dedo llega");
        let s = enviados[2].unwrap();
        assert_eq!(s.touches[0].id, -1, "sin «Touchpad touch», solo el clic");
        assert_eq!(s.buttons, BUTTON_TOUCHPAD);
        assert_eq!(enviados[3], None, "sin cambios no se manda");
    }

    #[test]
    fn igual_que_antes_teclado() {
        let t: Vec<_> = secuencia(Instant::now(), 4).collect();
        let teclado = Some(botones(BUTTON_CROSS));
        let enviados = comparar(&[
            (Entrada { teclado, ..entrada(t[0]) }, botones(BUTTON_L1)),
            // Escribiendo (teclado de la consola o PIN): la interfaz publica sin teclado.
            (entrada(t[1]), botones(BUTTON_L1)),
            (Entrada { teclado, ..entrada(t[2]) }, botones(0)),
            (Entrada { teclado, ..entrada(t[3]) }, botones(0)),
        ]);
        assert_eq!(enviados[0].unwrap().buttons, BUTTON_CROSS | BUTTON_L1, "teclado y mando juntos");
        assert_eq!(enviados[1].unwrap().buttons, BUTTON_L1);
        assert_eq!(enviados[2].unwrap().buttons, BUTTON_CROSS);
        assert_eq!(enviados[3], None);
    }

    #[test]
    fn igual_que_antes_pulso_del_menu() {
        let t: Vec<_> = secuencia(Instant::now(), 14).collect();
        let pulso = Some((BUTTON_PS, t[0]));
        let pasos: Vec<_> = t.iter().map(|&ti| (Entrada { pulso, ..entrada(ti) }, botones(0))).collect();
        let enviados = comparar(&pasos);
        assert_eq!(enviados[0].unwrap().buttons, BUTTON_PS, "el pulso sale enseguida");
        let fin = enviados.iter().rposition(|e| e.is_some()).unwrap();
        assert_eq!(enviados[fin].unwrap().buttons, 0, "y se suelta solo");
        assert_eq!(fin, 10, "a los 100 ms (atajos::PULSO)");
    }

    #[test]
    fn igual_que_antes_panel_y_botones_tragados() {
        let t: Vec<_> = secuencia(Instant::now(), 6).collect();
        let abierto = |ti| Entrada { panel_abierto: true, ..entrada(ti) };
        let enviados = comparar(&[
            (entrada(t[0]), botones(BUTTON_L1)),
            (abierto(t[1]), botones(BUTTON_L1)),
            // Se cierra el panel con ○ apretado: no llega hasta soltarlo.
            (abierto(t[2]), botones(BUTTON_MOON)),
            (entrada(t[3]), botones(BUTTON_MOON)),
            (entrada(t[4]), botones(BUTTON_MOON | BUTTON_CROSS)),
            (entrada(t[5]), botones(BUTTON_MOON)),
        ]);
        assert_eq!(enviados[1], Some(ControllerState::default()), "con el panel, el neutro");
        assert_eq!(enviados[2], None);
        assert_eq!(enviados[3], None, "○ sigue tragado");
        assert_eq!(enviados[4].unwrap().buttons, BUTTON_CROSS, "lo nuevo sí llega");
        assert_eq!(enviados[5].unwrap().buttons, 0);
    }

    #[test]
    fn igual_que_antes_neutro_al_soltar_y_sin_foco() {
        let t: Vec<_> = secuencia(Instant::now(), 4).collect();
        let sin_foco = |ti| Entrada { mandos_activos: false, ..entrada(ti) };
        let enviados = comparar(&[
            (entrada(t[0]), botones(BUTTON_CROSS)),
            (entrada(t[1]), botones(0)),
            (entrada(t[2]), botones(BUTTON_CROSS)),
            // La ventana pierde el foco sin «Control en segundo plano»: el neutro.
            (sin_foco(t[3]), botones(BUTTON_CROSS)),
        ]);
        assert_eq!(enviados[1], Some(ControllerState::default()), "al soltar, el neutro");
        assert_eq!(enviados[3], Some(ControllerState::default()), "sin foco, el neutro");
    }

    #[test]
    fn tope_entre_envios() {
        let t0 = Instant::now();
        let mut paso = Paso::default();
        assert!(paso.dar(&entrada(t0), botones(BUTTON_CROSS), t0).is_some());
        let t1 = t0 + Duration::from_millis(1);
        assert!(paso.dar(&entrada(t1), botones(0), t1).is_none(), "antes del mínimo, espera");
        let t2 = t0 + MINIMO_ENTRE_ENVIOS;
        assert_eq!(paso.dar(&entrada(t2), botones(0), t2), Some(botones(0)), "y sale en el paso siguiente");
    }

    // --- El hilo ---

    #[derive(Default)]
    struct MandoFalso {
        estado: Mutex<ControllerState>,
    }
    impl Mandos for MandoFalso {
        fn asignado(&self, _zona: u8) -> ControllerState {
            *bloquear(&self.estado)
        }
    }

    #[derive(Default)]
    struct ConsolaFalsa {
        cerrada: AtomicBool,
        enviados: Mutex<Vec<(Instant, ControllerState)>>,
        despues_de_cerrar: AtomicUsize,
    }
    impl Consola for ConsolaFalsa {
        fn activa(&self) -> bool {
            !self.cerrada.load(Ordering::Acquire)
        }
        fn enviar(&self, estado: &ControllerState) {
            if self.cerrada.load(Ordering::Acquire) {
                self.despues_de_cerrar.fetch_add(1, Ordering::Relaxed);
            }
            bloquear(&self.enviados).push((Instant::now(), *estado));
        }
    }

    fn esperar(cond: impl Fn() -> bool) -> bool {
        let fin = Instant::now() + Duration::from_secs(2);
        while Instant::now() < fin {
            if cond() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        false
    }

    #[test]
    fn el_hilo_manda_los_cambios_del_mando_sin_la_interfaz() {
        let mando = Arc::new(MandoFalso::default());
        let consola = Arc::new(ConsolaFalsa::default());
        let envio = EnvioMando::iniciar(mando.clone(), consola.clone());
        envio.publicar(entrada(Instant::now()));
        assert_eq!(bloquear(&consola.enviados).len(), 1, "la interfaz manda en el momento");
        *bloquear(&mando.estado) = botones(BUTTON_CROSS);
        assert!(
            esperar(|| bloquear(&consola.enviados).last().is_some_and(|(_, s)| s.buttons == BUTTON_CROSS)),
            "el hilo manda el cambio sin otro tick de la interfaz"
        );
        // Quieto: nada más (el envío periódico es del FeedbackSender).
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(bloquear(&consola.enviados).len(), 2);
    }

    #[test]
    fn sin_publicar_no_manda_nada() {
        let mando = Arc::new(MandoFalso::default());
        let consola = Arc::new(ConsolaFalsa::default());
        let _envio = EnvioMando::iniciar(mando.clone(), consola.clone());
        *bloquear(&mando.estado) = botones(BUTTON_CROSS);
        std::thread::sleep(Duration::from_millis(30));
        assert!(bloquear(&consola.enviados).is_empty());
    }

    #[test]
    fn interfaz_quieta_mas_de_la_vigencia_no_manda() {
        let mando = Arc::new(MandoFalso::default());
        let consola = Arc::new(ConsolaFalsa::default());
        let envio = EnvioMando::iniciar(mando.clone(), consola.clone());
        envio.publicar(entrada(Instant::now() - VIGENCIA - Duration::from_millis(10)));
        let n = bloquear(&consola.enviados).len();
        *bloquear(&mando.estado) = botones(BUTTON_CROSS);
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(bloquear(&consola.enviados).len(), n, "ventana minimizada: como antes, nada");
    }

    #[test]
    fn sesion_cerrandose_no_manda() {
        let mando = Arc::new(MandoFalso::default());
        let consola = Arc::new(ConsolaFalsa::default());
        let envio = EnvioMando::iniciar(mando.clone(), consola.clone());
        envio.publicar(entrada(Instant::now()));
        consola.cerrada.store(true, Ordering::Release);
        *bloquear(&mando.estado) = botones(BUTTON_CROSS);
        envio.publicar(entrada(Instant::now()));
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(bloquear(&consola.enviados).len(), 1);
        assert_eq!(consola.despues_de_cerrar.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn parar_espera_al_hilo_y_no_manda_mas() {
        let mando = Arc::new(MandoFalso::default());
        let consola = Arc::new(ConsolaFalsa::default());
        let mut envio = EnvioMando::iniciar(mando.clone(), consola.clone());
        envio.publicar(entrada(Instant::now()));
        // El mando moviéndose todo el tiempo mientras se para.
        let mover = {
            let mando = mando.clone();
            std::thread::spawn(move || {
                for i in 0..200u32 {
                    *bloquear(&mando.estado) = botones(if i % 2 == 0 { BUTTON_CROSS } else { 0 });
                    std::thread::sleep(Duration::from_millis(1));
                }
            })
        };
        std::thread::sleep(Duration::from_millis(50));
        envio.parar();
        let n = bloquear(&consola.enviados).len();
        envio.publicar(entrada(Instant::now()));
        mover.join().unwrap();
        assert_eq!(bloquear(&consola.enviados).len(), n, "nada después de parar");
        drop(envio);
        assert_eq!(Arc::strong_count(&mando), 1, "el hilo soltó los mandos");
        assert_eq!(Arc::strong_count(&consola), 1, "y la sesión");
    }

    // --- Medidas (a mano: `cargo test -p chiaki-input envio::tests::medir -- --ignored --nocapture`) ---

    fn pct(v: &mut [f64], p: f64) -> f64 {
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        v[((v.len() - 1) as f64 * p).round() as usize]
    }

    /// Un hilo que copia `de` a `a` cada `cada` (como el hilo de SDL o el que vuelca los mandos).
    fn etapa(de: Arc<Mutex<ControllerState>>, a: Arc<Mutex<ControllerState>>, cada: Duration, parar: Arc<AtomicBool>) -> JoinHandle<()> {
        std::thread::spawn(move || {
            while !parar.load(Ordering::Relaxed) {
                let s = *bloquear(&de);
                *bloquear(&a) = s;
                std::thread::sleep(cada);
            }
        })
    }

    struct Leido(Arc<Mutex<ControllerState>>);
    impl Mandos for Leido {
        fn asignado(&self, _zona: u8) -> ControllerState {
            *bloquear(&self.0)
        }
    }

    /// Del cambio en el mando (simulado) al envío a la consola: SDL lee cada 4 ms, el hilo de los
    /// mandos vuelca cada `vuelco`, y manda la interfaz en su tick (`tick`) o el hilo propio.
    fn latencia(vuelco: Duration, tick: Duration, hilo_propio: bool, cambios: usize) -> (f64, f64) {
        let fisico = Arc::new(Mutex::new(ControllerState::default()));
        let sdl = Arc::new(Mutex::new(ControllerState::default()));
        let leido = Arc::new(Mutex::new(ControllerState::default()));
        let parar = Arc::new(AtomicBool::new(false));
        let h1 = etapa(fisico.clone(), sdl.clone(), Duration::from_millis(4), parar.clone());
        // El hilo de los mandos: `poll()` y después `sleep(intervalo)`.
        let h2 = etapa(sdl.clone(), leido.clone(), vuelco, parar.clone());
        let consola = Arc::new(ConsolaFalsa::default());
        let mut envio = hilo_propio.then(|| EnvioMando::iniciar(Arc::new(Leido(leido.clone())), consola.clone()));
        // La interfaz: un tick cada `tick` (con lo de antes, o publicando para el hilo).
        let ui = {
            let (leido, consola, parar) = (leido.clone(), consola.clone(), parar.clone());
            let comun = envio.as_ref().map(|e| Arc::clone(&e.comun));
            std::thread::spawn(move || {
                let mut antes = Antes::default();
                while !parar.load(Ordering::Relaxed) {
                    let ahora = Instant::now();
                    match &comun {
                        Some(c) => {
                            *bloquear(&c.entrada) = Some(entrada(ahora));
                            c.paso(ahora, true);
                        }
                        None => {
                            if let Some(s) = antes.tick(&entrada(ahora), *bloquear(&leido), ahora) {
                                consola.enviar(&s);
                            }
                        }
                    }
                    std::thread::sleep(tick);
                }
            })
        };
        let mut lat = Vec::new();
        let mut semilla = 0x2545_f491_4f6c_dd1du64;
        for i in 0..cambios {
            semilla ^= semilla << 13;
            semilla ^= semilla >> 7;
            semilla ^= semilla << 17;
            std::thread::sleep(Duration::from_millis(40 + semilla % 40));
            let b = if i % 2 == 0 { BUTTON_CROSS } else { BUTTON_L1 };
            let t0 = Instant::now();
            *bloquear(&fisico) = botones(b);
            let fin = t0 + Duration::from_millis(500);
            loop {
                if let Some((t, _)) = bloquear(&consola.enviados).iter().rev().find(|(_, s)| s.buttons == b) {
                    if *t >= t0 {
                        lat.push(t.duration_since(t0).as_secs_f64() * 1000.0);
                        break;
                    }
                }
                if Instant::now() > fin {
                    break;
                }
                std::thread::sleep(Duration::from_micros(200));
            }
        }
        parar.store(true, Ordering::Relaxed);
        if let Some(e) = envio.as_mut() {
            e.parar();
        }
        for h in [h1, h2, ui] {
            h.join().unwrap();
        }
        assert!(lat.len() * 10 >= cambios * 9, "se perdieron cambios: {}/{cambios}", lat.len());
        (pct(&mut lat.clone(), 0.5), pct(&mut lat, 0.95))
    }

    #[test]
    #[ignore = "medida: tarda ~1 min"]
    fn medir_latencia_mando_a_envio() {
        let n = 250;
        let ms = Duration::from_millis;
        // 165 Hz: la interfaz dibuja cada 2 refrescos (tope de 12 ms) = 12,1 ms; 60 Hz: 16,7 ms.
        for (nombre, tick) in [("165 Hz", Duration::from_micros(12_121)), ("60 Hz", Duration::from_micros(16_667))] {
            let (a50, a95) = latencia(ms(50), tick, false, n);
            let (b50, b95) = latencia(ms(4), tick, false, n);
            let (c50, c95) = latencia(ms(4), tick, true, n);
            println!(
                "monitor {nombre}: antes p50 {a50:.1} p95 {a95:.1} ms | lectura cada 4 ms p50 {b50:.1} p95 {b95:.1} ms | \
                 + hilo propio p50 {c50:.1} p95 {c95:.1} ms"
            );
        }
    }

    #[test]
    fn la_pantalla_tactil_se_suma_al_mando() {
        let t: Vec<_> = secuencia(Instant::now(), 3).collect();
        let mut paso = Paso::default();
        let pantalla = con_toque(chiaki_core::controller::BUTTON_TOUCHPAD);
        let e = Entrada { pantalla: Some(pantalla), ..entrada(t[0]) };
        let mando = botones(chiaki_core::controller::BUTTON_CROSS);
        let s = paso.dar(&e, mando, t[0]).unwrap();
        assert_eq!(s.buttons, chiaki_core::controller::BUTTON_CROSS | chiaki_core::controller::BUTTON_TOUCHPAD);
        assert_eq!(s.touches[0].id, 3);
        // Sin «Touchpad touch», de la pantalla solo llega el clic.
        let e = Entrada { toques: false, ..e };
        let s = paso.dar(&e, mando, t[1]).unwrap();
        assert!(s.touches.iter().all(|x| x.id == -1));
        assert_ne!(s.buttons & chiaki_core::controller::BUTTON_TOUCHPAD, 0);
        // Con el menú rápido abierto, nada.
        let e = Entrada { panel_abierto: true, ..e };
        assert_eq!(paso.dar(&e, mando, t[2]), Some(ControllerState::default()));
    }

    #[test]
    #[ignore = "medida"]
    fn medir_periodo_del_hilo() {
        // ¿Da Windows 4 ms con `sleep`? (el hilo usa el temporizador de alta resolución de std).
        let mut v = Vec::new();
        let mut siguiente = Instant::now();
        let mut antes = Instant::now();
        for _ in 0..500 {
            siguiente += INTERVALO;
            let ahora = Instant::now();
            if siguiente > ahora {
                std::thread::sleep(siguiente - ahora);
            }
            let t = Instant::now();
            v.push(t.duration_since(antes).as_secs_f64() * 1000.0);
            antes = t;
        }
        println!("period p50 {:.2} ms, p95 {:.2} ms, max {:.2} ms", pct(&mut v.clone(), 0.5), pct(&mut v.clone(), 0.95), pct(&mut v, 1.0));
    }
}
