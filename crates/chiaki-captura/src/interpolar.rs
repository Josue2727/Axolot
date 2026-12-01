// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Fluidez AMD: imágenes intermedias con AMF FRC entre los fotogramas de la capturadora (idea
//! de Veyra-NRVideo). Por cada imagen nueva del juego que llega:
//!
//! 1. se convierte a RGB en la GPU ([`Gpu::a_rgb`]) y se envía a FRC;
//! 2. extra: su hora se repara al compás del juego ([`Compas`]: por la capturadora llegan
//!    desparejas, 17 y 50 ms en vez de 33 y 33);
//! 3. extra: las intermedias pasan por el candado del HUD ([`Cerrojo`]) a texturas propias;
//! 4. extra: todo va a una cola, cada imagen a su hora (las intermedias repartidas a partes
//!    iguales entre el real anterior y este), y [`Fluidez::toca`] las pone cuando toca, con un
//!    temporizador de alta resolución. Antes la intermedia salía al llegar el real y el real
//!    medio intervalo después, anclados a la llegada desigual.
//!
//! Las imágenes repetidas (juegos a 30 fps por una capturadora a 60) se quitan antes
//! ([`fluidez::repetido`], o una de cada dos con la cadencia «60 → 30»). Con ×2 el retraso extra
//! es medio fotograma más ~2 ms de GPU. Solo en GPUs AMD con el driver Adrenalin (amfrt64.dll);
//! en las demás [`Fluidez::nueva`] lo explica.
//!
//! Cuántas imágenes por tramo ([`compas::multiplicador`]): las que caben en el monitor; con
//! FreeSync (el visor presenta sin esperar el refresco, ver `vrr.rs`), hasta ×4 con la IA. Si no
//! cabe ni ×2, se ve el video normal (al compás) y el menú dice «Faltan Hz».
//!
//! Extra: con el motor de IA ([`Fluidez::nueva_ia`], `crate::fluidez_ia`) las intermedias las
//! genera AMD FSR Frame Generation 4 en vez de FRC (una o varias por tramo).

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Graphics::Direct3D11::{ID3D11ShaderResourceView, ID3D11Texture2D};
use windows::Win32::Graphics::Gdi::{
    DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW, GetMonitorInfoW, HMONITOR,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MONITORINFOEXW, MonitorFromWindow,
};
use windows::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, SetWaitableTimer,
    TIMER_ALL_ACCESS,
};
use windows::core::{Interface, PCWSTR};

use crate::Fotograma;
use crate::cerrojo::Cerrojo;
use crate::compas::{self, AjustesFluidez, Cadencia, Compas, Plan};
use crate::fluidez::{muestra, repetido};
use crate::fluidez_ia::{MotorIa, Salida};
use crate::pantalla::Gpu;

/// Temporizador de espera de alta resolución (~0,5 ms), para mostrar el fotograma real a su
/// hora aunque Windows tenga el reloj a 15,6 ms.
pub struct Temporizador(pub HANDLE);

impl Temporizador {
    pub fn nuevo() -> windows::core::Result<Temporizador> {
        // SAFETY: crea un temporizador propio sin nombre.
        unsafe {
            CreateWaitableTimerExW(
                None,
                None,
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS.0,
            )
            .map(Temporizador)
        }
    }

    /// Se señala dentro de `d`.
    pub fn armar(&self, d: Duration) {
        // Negativo = relativo, en unidades de 100 ns.
        let t = -((d.as_nanos() / 100).max(1) as i64);
        // SAFETY: temporizador propio y vivo.
        let _ = unsafe { SetWaitableTimer(self.0, &t, 0, None, None, false) };
    }
}

impl Drop for Temporizador {
    fn drop(&mut self) {
        // SAFETY: handle propio.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Quién genera las intermedias.
enum Motor {
    /// AMF FRC (del driver AMD).
    Frc {
        amf: chiaki_amf::Amf,
        frc: Option<(chiaki_amf::Frc, (u32, u32))>,
    },
    /// Extra: AMD FSR Frame Generation 4 (IA, Radeon RX 9000).
    Ia(Box<MotorIa>),
}

/// Una intermedia recién hecha, antes de pasarla a una textura propia.
enum Hecha {
    Frc(chiaki_amf::Textura),
    Ia(ID3D11ShaderResourceView),
}

/// Extra: una imagen que espera su hora en la cola.
struct Cuadro {
    hora: Instant,
    vista: ID3D11ShaderResourceView,
    /// Si es un real, cuándo llegó su fotograma (para las estadísticas).
    real: Option<Instant>,
    /// De qué tramo es (los de hace dos tramos ya no van: sus texturas se reusan).
    tramo: u64,
}

/// Extra: lo que pasó al mirar la cola ([`Fluidez::toca`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toca {
    /// Nada todavía.
    Nada,
    /// Se puso una intermedia: hay que presentar.
    Intermedia,
    /// Se puso un real (llegó en ese instante): hay que presentar.
    Real(Instant),
}

/// Extra: se toma como «ya» lo que toca dentro de esto (el temporizador despierta con ~0,5 ms
/// de error).
const ADELANTO: Duration = Duration::from_micros(500);
/// Tramos anteriores que pueden seguir en la cola (más viejos, se saltan): con el retraso de un
/// cambio de ritmo, el real de dos tramos atrás puede no haberse mostrado aún.
const ATRAS: u64 = 2;

pub struct Fluidez {
    motor: Motor,
    /// Extra: a qué hora va cada imagen (ver `compas.rs`).
    compas: Compas,
    /// Extra: imágenes por tramo (1 = solo el real; 0 = todavía no se eligió) y el cambio que
    /// espera la histéresis.
    n: u32,
    cambio: Option<(u32, Instant)>,
    previa: Vec<u8>,
    actual: Vec<u8>,
    /// Extra: lo que espera su hora, en orden (antes, solo el real tras la intermedia).
    cola: VecDeque<Cuadro>,
    tramo: u64,
    /// Extra: el real anterior (para el candado del HUD).
    real_previo: Option<ID3D11ShaderResourceView>,
    /// Extra: candado del HUD y texturas propias de las intermedias.
    cerrojo: Option<Cerrojo>,
    /// Extra: el candado no se pudo crear (no se intenta otra vez).
    cerrojo_no: bool,
    /// Extra: cadencia fija «60 → 30»: el último fotograma tomado y si se saltó el anterior.
    ultimo_tomado: Option<Instant>,
    saltado: bool,
    /// Extra: tras crearse, FRC repite la imagen anterior en su primera intermedia (lo notó
    /// Veyra): esa no se muestra.
    frc_tirar: bool,
    /// Intermedias mostradas (para las estadísticas).
    pub intermedias: u64,
    /// Extra: imágenes que llegaron tarde a su hora y no se mostraron.
    pub saltadas: u64,
    /// El tramo de la última imagen que salió de la cola.
    mostrado: u64,
    /// Lo que salió mal al crear o usar FRC (se apaga sola y se avisa una vez).
    pub fallo: Option<String>,
    /// Extra: el mismo fallo en corto, para la fila del menú (solo con la IA).
    pub fallo_corto: Option<String>,
    /// El error técnico del fallo (para el log y las pruebas).
    pub detalle: Option<String>,
    /// La primera vez el driver tarda ~8 s en compilar los shaders de FRC: se hace en otro
    /// hilo y, mientras, se ve el video normal (sin congelar la imagen).
    preparado: Arc<AtomicBool>,
    /// Hz del monitor del visor (ver [`Fluidez::monitor`]).
    hz: Option<u32>,
    /// Monitor y cuándo se miraron sus Hz.
    visto: Option<(isize, Instant)>,
    /// Las intermedias no caben en el monitor: se ve el video normal (el menú lo dice).
    pub sin_margen: bool,
    /// Extra: lo elegido en Ajustes (multiplicador, candado del HUD, cadencia).
    pub ajustes: AjustesFluidez,
    /// Extra: el monitor del visor tiene FreeSync y se presenta sin esperar el refresco fijo
    /// (lo pone el visor): cada imagen sale a su hora y caben más.
    pub vrr: bool,
}

/// Cada cuánto se vuelven a mirar los Hz del monitor.
const REPASO_HZ: Duration = Duration::from_secs(2);

/// Hz del modo actual de un monitor (`None` si Windows no lo dice).
fn hz_de(mon: HMONITOR) -> Option<u32> {
    modo_de(mon).map(|m| m.hz)
}

/// Extra: el modo actual de un monitor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Modo {
    pub hz: u32,
    pub ancho: u32,
    pub alto: u32,
}

/// Extra: el modo actual de un monitor (`None` si Windows no lo dice).
pub fn modo_de(mon: HMONITOR) -> Option<Modo> {
    // SAFETY: estructuras propias con su tamaño puesto; el nombre del dispositivo termina en 0.
    unsafe {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(
            mon,
            (&mut info as *mut MONITORINFOEXW).cast::<MONITORINFO>(),
        )
        .as_bool()
        {
            return None;
        }
        let mut modo = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        if !EnumDisplaySettingsW(
            PCWSTR(info.szDevice.as_ptr()),
            ENUM_CURRENT_SETTINGS,
            &mut modo,
        )
        .as_bool()
        {
            return None;
        }
        // 0 y 1 significan «el predeterminado del hardware».
        (modo.dmDisplayFrequency > 1).then_some(Modo {
            hz: modo.dmDisplayFrequency,
            ancho: modo.dmPelsWidth,
            alto: modo.dmPelsHeight,
        })
    }
}

/// Crea un FRC de usar y tirar en otro dispositivo para que el driver deje los shaders en su
/// caché; el de verdad tarda luego ~35 ms.
fn calentar(listo: Arc<AtomicBool>, tam: (u32, u32)) {
    let r = std::thread::Builder::new()
        .name("fluidez-amd".into())
        .spawn(move || {
            let t0 = Instant::now();
            let r = Gpu::nueva().map_err(|e| e.to_string()).and_then(|g| {
                // SAFETY: dispositivo propio de este hilo, vivo durante la llamada.
                let amf = unsafe { chiaki_amf::Amf::cargar(g.dispositivo().as_raw()) }
                    .map_err(|e| e.to_string())?;
                chiaki_amf::Frc::nuevo(&amf, chiaki_amf::Formato::Bgra, tam)
                    .map(drop)
                    .map_err(|e| e.to_string())
            });
            match r {
                Ok(()) => tracing::info!(
                    "capture: AMD frame interpolation prepared in {:.1?}",
                    t0.elapsed()
                ),
                Err(e) => tracing::warn!("capture: could not prepare AMD frame interpolation: {e}"),
            }
            listo.store(true, Ordering::Release);
        });
    if r.is_err() {
        // Sin hilo: se prepara al usarla (puede congelar la imagen unos segundos la primera vez).
    }
}

impl Fluidez {
    fn con(motor: Motor, preparado: Arc<AtomicBool>) -> Fluidez {
        Fluidez {
            motor,
            compas: Compas::default(),
            n: 0,
            cambio: None,
            previa: Vec::new(),
            actual: Vec::new(),
            cola: VecDeque::new(),
            tramo: 0,
            real_previo: None,
            cerrojo: None,
            cerrojo_no: false,
            ultimo_tomado: None,
            saltado: false,
            frc_tirar: false,
            intermedias: 0,
            saltadas: 0,
            mostrado: 0,
            fallo: None,
            fallo_corto: None,
            detalle: None,
            preparado,
            hz: None,
            visto: None,
            sin_margen: false,
            ajustes: AjustesFluidez::default(),
            vrr: false,
        }
    }

    /// Carga AMF sobre el dispositivo del visor. Falla con un texto para el usuario si la GPU no
    /// es AMD o falta el driver.
    pub fn nueva(gpu: &Gpu) -> Result<Fluidez, String> {
        // SAFETY: el dispositivo vive lo que el visor y se usa desde este hilo.
        let amf = unsafe { chiaki_amf::Amf::cargar(gpu.dispositivo().as_raw()) }.map_err(|e| {
            tracing::info!("capture: AMD frame interpolation unavailable: {e}");
            match e {
                chiaki_amf::Error::NoEsAmd { .. } => chiaki_i18n::t!("capture.fluidez.no_amd"),
                _ => chiaki_i18n::t!("capture.fluidez.sin_amf"),
            }
            .to_owned()
        })?;
        let listo = Arc::new(AtomicBool::new(false));
        calentar(listo.clone(), gpu.tam_video().unwrap_or((1920, 1080)));
        Ok(Fluidez::con(Motor::Frc { amf, frc: None }, listo))
    }

    /// Extra: la fluidez con IA (AMD FSR Frame Generation 4). Falla al momento solo si la GPU
    /// no es AMD; lo demás (bajar las DLL de AMD, que no sea una RX 9000) se ve al prepararse en
    /// otro hilo y llega como [`Fluidez::fallo`].
    pub fn nueva_ia(gpu: &Gpu) -> Result<Fluidez, String> {
        // SAFETY: el dispositivo vive lo que el visor y se usa desde este hilo.
        if let Err(e) = unsafe { chiaki_amf::Amf::cargar(gpu.dispositivo().as_raw()) } {
            tracing::info!("capture: AMD frame generation unavailable: {e}");
            if let chiaki_amf::Error::NoEsAmd { .. } = e {
                return Err(t_no_amd());
            }
        }
        Ok(Fluidez::con(
            Motor::Ia(Box::new(MotorIa::nuevo(
                gpu.tam_video().unwrap_or((1920, 1080)),
            ))),
            Arc::new(AtomicBool::new(true)),
        ))
    }

    /// Extra: ¿genera las intermedias con IA (FSR FG) en vez de FRC?
    pub fn es_ia(&self) -> bool {
        matches!(self.motor, Motor::Ia(_))
    }

    /// Extra: ¿ya puede generar intermedias? (FRC: shaders del driver listos; IA: DLL de AMD
    /// bajadas y FSR FG preparado, o el fallo ya se sabe).
    pub fn listo(&self) -> bool {
        match &self.motor {
            Motor::Frc { .. } => self.preparado.load(Ordering::Acquire),
            Motor::Ia(m) => m.preparado(),
        }
    }

    /// Extra: lo que está haciendo mientras se prepara la IA («Bajando de AMD… 40 %»).
    pub fn progreso(&self) -> Option<String> {
        match &self.motor {
            Motor::Ia(m) => m.progreso(),
            Motor::Frc { .. } => None,
        }
    }

    /// Mira los Hz del monitor donde está la ventana del visor (cada [`REPASO_HZ`] o al
    /// cambiar de monitor).
    pub fn monitor(&mut self, hwnd: HWND) {
        // SAFETY: MonitorFromWindow acepta cualquier HWND (con uno inválido da el más cercano).
        let mon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        let m = mon.0 as isize;
        if self
            .visto
            .is_some_and(|(v, t)| v == m && t.elapsed() < REPASO_HZ)
        {
            return;
        }
        let hz = hz_de(mon);
        if hz != self.hz {
            tracing::info!("capture: monitor refresh rate {hz:?} Hz");
        }
        self.hz = hz;
        self.visto = Some((m, Instant::now()));
    }

    /// Extra: imágenes que se muestran por cada imagen del juego (1 = solo los reales).
    pub fn multiplicador(&self) -> u32 {
        self.n.max(1)
    }

    /// Extra: ¿este fotograma es una imagen nueva del juego? Con la cadencia automática, si
    /// cambió; con «60 → 30», uno de cada dos al mismo compás (si la escena se queda quieta, el
    /// repetido cuenta igual, para no perder el paso).
    fn tomar(&mut self, llegada: Instant) -> bool {
        let igual = repetido(&self.previa, &self.actual);
        let t = self.compas.periodo();
        let tomar = match (self.ajustes.cadencia, self.ultimo_tomado) {
            // Solo tiene sentido con una capturadora de 50 o 60 Hz.
            (Cadencia::Treinta, Some(u)) if t < 0.025 => {
                let d = llegada.saturating_duration_since(u).as_secs_f64();
                d >= 1.5 * t && (!igual || self.saltado)
            }
            _ => !igual,
        };
        if tomar {
            self.ultimo_tomado = Some(llegada);
            self.saltado = false;
        } else {
            self.saltado = true;
        }
        tomar
    }

    /// Extra: cuántas imágenes por tramo (ver [`compas::multiplicador`]). Un cambio vale si dura
    /// [`chiaki_amf::ritmo::HISTERESIS`] (una ráfaga del USB no lo prende y apaga).
    fn elegir_n(&mut self, ahora: Instant) -> u32 {
        // Sin saber aún a cuántos fps va el juego (la recta pide unos cuantos), no se decide
        // (solo los reales): con 60 fps en 60 Hz no caben y se verían intermedias un segundo.
        if self.n == 0 && !self.compas.con_recta() {
            return 0;
        }
        let maximo = match &self.motor {
            Motor::Frc { .. } => 2,
            Motor::Ia(m) => 1 + m.maximo() as u32,
        };
        let quiere = compas::multiplicador(
            self.ajustes.multiplicador,
            maximo,
            self.compas.fps(),
            self.hz,
            self.vrr,
        );
        let cambia = if self.n == 0 || quiere == self.n {
            self.cambio = None;
            self.n != quiere
        } else {
            match self.cambio {
                Some((q, desde)) if q == quiere => {
                    ahora.saturating_duration_since(desde) >= chiaki_amf::ritmo::HISTERESIS
                }
                _ => {
                    self.cambio = Some((quiere, ahora));
                    false
                }
            }
        };
        if cambia {
            self.cambio = None;
            self.n = quiere;
            tracing::info!(
                "capture: frame generation ×{quiere} ({:?} Hz{}, {:.1?} fps)",
                self.hz,
                if self.vrr { ", FreeSync" } else { "" },
                self.compas.fps()
            );
        }
        let sin = self.n < 2;
        if sin != self.sin_margen && sin {
            tracing::info!("capture: AMD frame interpolation paused: monitor Hz too low");
        }
        self.sin_margen = sin;
        self.n
    }

    /// Fotograma nuevo, ya subido a la GPU. Si es una imagen nueva del juego, genera sus
    /// intermedias y las pone en la cola con el real, cada una a su hora ([`Fluidez::toca`]).
    /// Devuelve si hay que presentar ya (primer fotograma o tras un corte: el real, ya en
    /// `gpu.fuente_rgb`).
    pub fn llega(&mut self, gpu: &mut Gpu, f: &Fotograma, matriz: [[f32; 4]; 3]) -> bool {
        self.compas.fotograma(f.llegada);
        let (w, h) = (f.ancho as usize, f.alto as usize);
        muestra(&f.datos, f.sub, w, h, &mut self.actual);
        if !self.tomar(f.llegada) {
            return false;
        }
        std::mem::swap(&mut self.previa, &mut self.actual);
        let intervalo = self.compas.reparar(f.llegada);
        let Some((tex, real)) = gpu.a_rgb(matriz) else {
            return true;
        };
        let previo = self.real_previo.replace(real.clone());
        let reiniciar = intervalo.is_none() || previo.is_none();
        let n = if self.fallo.is_some() {
            1
        } else {
            self.elegir_n(Instant::now())
        };
        // Sin Hz de sobra el motor sigue recibiendo todo (así vuelve al instante si cambia de
        // monitor), pero se muestra solo el real.
        let hechas = if self.fallo.is_some() {
            Vec::new()
        } else {
            self.generar(gpu, &tex, f, reiniciar, intervalo, n.max(2) as usize - 1)
        };
        // AMF deja su estado (shaders y enlaces de cómputo) en el contexto inmediato; lo que
        // sigue y cada pasada del visor ponen el suyo desde cero.
        // SAFETY: contexto inmediato del visor, en su hilo.
        unsafe { gpu.ctx.ClearState() };
        self.quietud(gpu, previo.as_ref(), &real, reiniciar);
        let vistas = if n >= 2 {
            self.pasar(gpu, &real, hechas, n)
        } else {
            Vec::new()
        };
        let plan = self.compas.horario(Instant::now(), 1 + vistas.len() as u32);
        self.tramo += 1;
        match plan {
            Plan::Ya => {
                self.saltadas += self.cola.len() as u64;
                self.cola.clear();
                gpu.fuente_rgb = Some(real);
                true
            }
            Plan::Horas {
                intermedias,
                real: hora,
            } => {
                let tramo = self.tramo;
                let antes = self.cola.len();
                self.cola.retain(|c| c.tramo + ATRAS >= tramo);
                self.saltadas += (antes - self.cola.len()) as u64;
                for (h, v) in intermedias.into_iter().zip(vistas) {
                    self.cola.push_back(Cuadro {
                        hora: h,
                        vista: v,
                        real: None,
                        tramo,
                    });
                }
                self.cola.push_back(Cuadro {
                    hora,
                    vista: real,
                    real: Some(f.llegada),
                    tramo,
                });
                false
            }
        }
    }

    /// Manda el fotograma nuevo al motor y devuelve las intermedias que dio (`cuantas` como
    /// mucho, en orden). Si falla, deja [`Fluidez::fallo`].
    fn generar(
        &mut self,
        gpu: &Gpu,
        tex: &ID3D11Texture2D,
        f: &Fotograma,
        reiniciar: bool,
        intervalo: Option<Duration>,
        cuantas: usize,
    ) -> Vec<Hecha> {
        match &mut self.motor {
            Motor::Frc { amf, frc } => {
                let tam = (f.ancho, f.alto);
                if frc.as_ref().is_none_or(|(_, t)| *t != tam) {
                    if !self.preparado.load(Ordering::Acquire) {
                        // Todavía compilando los shaders: el video sigue sin intermedias.
                        return Vec::new();
                    }
                    // La primera vez en cada versión del exe el driver compila los shaders (~7 s).
                    let t0 = Instant::now();
                    match chiaki_amf::Frc::nuevo(amf, chiaki_amf::Formato::Bgra, tam) {
                        Ok(nuevo) => {
                            tracing::info!(
                                "capture: AMD frame interpolation ready for {}×{} in {:.0?}",
                                tam.0,
                                tam.1,
                                t0.elapsed()
                            );
                            *frc = Some((nuevo, tam));
                            self.frc_tirar = true;
                        }
                        Err(e) => {
                            tracing::warn!("capture: FRC did not start: {e}");
                            self.detalle = Some(format!("Frc::nuevo: {e}"));
                            self.fallo = Some(chiaki_i18n::t!("capture.fluidez.fallo").to_owned());
                            return Vec::new();
                        }
                    }
                }
                let Some((frc, _)) = frc.as_mut() else {
                    return Vec::new();
                };
                if reiniciar {
                    frc.reiniciar();
                }
                // SAFETY: textura BGRA del mismo dispositivo, del tamaño de FRC, ya sin enlazar
                // como destino (ver `Gpu::a_rgb`); mismo hilo.
                let enviado = unsafe { frc.enviar(tex.as_raw()) };
                // Se recoge siempre la salida (si no, la cola de AMF se llena).
                match enviado.and_then(|()| frc.intermedio()) {
                    Ok(Some(t)) if !reiniciar => {
                        if std::mem::take(&mut self.frc_tirar) {
                            Vec::new()
                        } else {
                            vec![Hecha::Frc(t)]
                        }
                    }
                    Ok(_) => Vec::new(),
                    Err(e) => {
                        tracing::warn!("capture: FRC failed: {e}");
                        self.detalle = Some(format!("Frc: {e}"));
                        self.fallo = Some(chiaki_i18n::t!("capture.fluidez.fallo").to_owned());
                        Vec::new()
                    }
                }
            }
            Motor::Ia(m) => {
                let delta_ms = intervalo.map_or(1000.0 / 60.0, |i| i.as_secs_f32() * 1000.0);
                match m.procesar(gpu, tex, f, reiniciar, delta_ms, cuantas) {
                    Salida::Intermedias(v) => v.into_iter().map(Hecha::Ia).collect(),
                    Salida::Nada => Vec::new(),
                    Salida::Fallo(motivo, detalle) => {
                        tracing::warn!("capture: AMD frame generation failed: {detalle}");
                        self.detalle = Some(detalle);
                        self.fallo = Some(motivo.largo());
                        self.fallo_corto = Some(motivo.corto());
                        Vec::new()
                    }
                }
            }
        }
    }

    /// Extra: el candado del HUD (se crea al saber el tamaño) mira qué no cambió entre el real
    /// anterior y el nuevo.
    fn quietud(
        &mut self,
        gpu: &Gpu,
        previo: Option<&ID3D11ShaderResourceView>,
        real: &ID3D11ShaderResourceView,
        reiniciar: bool,
    ) {
        if let Some(tam) = gpu.tam_video()
            && !self.cerrojo_no
            && self.cerrojo.as_ref().map(Cerrojo::tam) != Some(tam)
        {
            self.cerrojo = match Cerrojo::nuevo(gpu.dispositivo(), tam) {
                Ok(c) => Some(c),
                Err(e) => {
                    tracing::warn!("capture: HUD lock unavailable ({e}); frames shown as made");
                    self.cerrojo_no = true;
                    None
                }
            };
        }
        if let Some(c) = self.cerrojo.as_mut() {
            match previo {
                Some(a) if !reiniciar => c.par(a, real),
                _ => c.reiniciar(),
            }
        }
    }

    /// Extra: pasa las intermedias por el candado del HUD a texturas propias, que pueden
    /// esperar en la cola aunque FRC o FSR FG reusen las suyas.
    fn pasar(
        &mut self,
        gpu: &Gpu,
        real: &ID3D11ShaderResourceView,
        hechas: Vec<Hecha>,
        n: u32,
    ) -> Vec<ID3D11ShaderResourceView> {
        // Las de este tramo y las de los anteriores que pueden seguir en la cola.
        let vivas = (ATRAS as usize + 1) * (n as usize - 1) + 1;
        let fuerza = if self.ajustes.hud { 1.0 } else { 0.0 };
        let mut vistas = Vec::with_capacity(hechas.len());
        for h in hechas {
            let g = match h {
                // SAFETY: textura viva mientras `t`; se copia a una propia antes de soltarla.
                Hecha::Frc(t) => unsafe { gpu.copiar_raw(t.as_raw()) },
                // La de FSR FG es suya hasta el próximo fotograma distinto (el orden en la GPU
                // lo da la fence del puente).
                Hecha::Ia(v) => Some(v),
            };
            let Some(g) = g else {
                tracing::debug!("capture: FRC output does not match the video size or format");
                continue;
            };
            let v = match self.cerrojo.as_mut().map(|c| c.aplicar(&g, real, fuerza, vivas)) {
                Some(Ok(v)) => v,
                Some(Err(e)) => {
                    tracing::warn!("capture: HUD lock failed ({e}); frames shown as made");
                    self.cerrojo = None;
                    self.cerrojo_no = true;
                    g
                }
                None => g,
            };
            vistas.push(v);
        }
        vistas
    }

    /// Cuándo toca la próxima imagen de la cola.
    pub fn proximo(&self) -> Option<Instant> {
        self.cola.front().map(|c| c.hora)
    }

    /// Si ya toca, pone la imagen que va (si hay varias atrasadas, la última: las otras se
    /// saltan) y dice cuál fue.
    pub fn toca(&mut self, gpu: &mut Gpu, ahora: Instant) -> Toca {
        let mut va: Option<Cuadro> = None;
        while self.cola.front().is_some_and(|c| c.hora <= ahora + ADELANTO) {
            let c = self.cola.pop_front();
            if va.replace(c.expect("cola")).is_some() {
                self.saltadas += 1;
            }
        }
        let Some(c) = va else {
            return Toca::Nada;
        };
        gpu.fuente_rgb = Some(c.vista);
        self.mostrado = c.tramo;
        match c.real {
            Some(t) => Toca::Real(t),
            None => {
                self.intermedias += 1;
                Toca::Intermedia
            }
        }
    }

    /// Fotogramas distintos por segundo que llegan (para el menú: «30 → 120»).
    pub fn fps(&self) -> Option<f64> {
        self.compas.fps()
    }

    /// Corte (sin señal, cambio de modo): lo siguiente no se interpola con lo anterior.
    pub fn reiniciar(&mut self) {
        self.compas.reiniciar();
        self.previa.clear();
        self.cola.clear();
        self.real_previo = None;
        self.ultimo_tomado = None;
        if let Some(c) = self.cerrojo.as_mut() {
            c.reiniciar();
        }
        if let Motor::Ia(m) = &mut self.motor {
            m.reiniciar();
        }
    }
}

/// «Solo AMD» (como la fluidez con FRC).
fn t_no_amd() -> String {
    chiaki_i18n::t!("capture.fluidez.no_amd").to_owned()
}

impl Drop for Fluidez {
    fn drop(&mut self) {
        tracing::info!(
            "capture: AMD frame interpolation ({}) off after {} intermediate frames \
             ({} late and skipped; {} frames on the repaired beat, {} not)",
            match &self.motor {
                Motor::Frc { .. } => "FRC".to_owned(),
                Motor::Ia(m) => format!("FSR FG {}", m.version().unwrap_or("?")),
            },
            self.intermedias,
            self.saltadas,
            self.compas.reparados,
            self.compas.sin_reparar
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formato::{Matriz, Rango, Sub, yuv_a_rgb};

    /// YUY2 1080p con una barra clara en `x` sobre fondo gris.
    fn barra(x: usize, seq: u64, llegada: Instant) -> Fotograma {
        let (w, h) = (1920usize, 1080usize);
        let mut datos = vec![0u8; w * h * 2];
        for (i, px) in datos.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let col = (i * 2) % w;
            let y = if (x..x + 120).contains(&col) { 220 } else { 60 };
            px.copy_from_slice(&[y, 128, y, 128]);
        }
        Fotograma {
            datos,
            sub: Sub::Yuy2,
            ancho: w as u32,
            alto: h as u32,
            llegada,
            secuencia: seq,
            negro: false,
            senal: None,
        }
    }

    /// Espera hasta `t` (las llegadas de las pruebas son de verdad, como en el visor).
    fn hasta(t: Instant) {
        if let Some(d) = t.checked_duration_since(Instant::now()) {
            std::thread::sleep(d);
        }
    }

    /// Como el bucle del visor hasta `limite`: cada imagen de la cola a su hora. Devuelve lo que
    /// se mostró (qué fue, de qué tramo y la vista).
    fn mostrar_hasta(
        fl: &mut Fluidez,
        gpu: &mut Gpu,
        limite: Instant,
    ) -> Vec<(Toca, u64, ID3D11ShaderResourceView)> {
        let mut v = Vec::new();
        while let Some(p) = fl.proximo().filter(|p| *p < limite) {
            hasta(p);
            let k = fl.toca(gpu, Instant::now());
            if k != Toca::Nada {
                v.push((k, fl.mostrado, gpu.fuente_rgb.clone().expect("algo que mostrar")));
            }
        }
        v
    }

    /// Camino completo en la GPU AMD con FRC, a 30 fps por una capturadora a 60: las repetidas
    /// fuera, cada tramo con una intermedia y el real en la cola, a su hora (nunca antes de
    /// llegar, nunca más de un intervalo y pico después) y nada se salta.
    /// `cargo test -p chiaki-captura fluidez_en_la_gpu -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn fluidez_en_la_gpu() {
        let mut gpu = Gpu::nueva().expect("D3D11");
        let mut fl = match Fluidez::nueva(&gpu) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("sin AMD en el adaptador por defecto: {e}");
                return;
            }
        };
        let mat = yuv_a_rgb(Matriz::Bt709, Rango::Limitado);
        // Sin intermedias mientras el driver prepara FRC (en otro hilo).
        let espera = Instant::now();
        while !fl.preparado.load(Ordering::Acquire) {
            assert!(espera.elapsed() < Duration::from_secs(30), "no se preparó");
            std::thread::sleep(Duration::from_millis(20));
        }
        eprintln!("preparada en {:?}", espera.elapsed());
        fl.hz = Some(165);
        let t0 = Instant::now() + Duration::from_millis(5);
        let mut tiempos = Vec::new();
        let mut mostradas = Vec::new();
        for i in 0..24u64 {
            let llegada = t0 + Duration::from_millis(i * 33);
            hasta(llegada);
            let f = barra(200 + 40 * (i % 30) as usize, i * 2, llegada);
            gpu.subir(&f).unwrap();
            let t = Instant::now();
            let ya = fl.llega(&mut gpu, &f, mat);
            tiempos.push(t.elapsed());
            assert!(fl.fallo.is_none(), "{:?}", fl.detalle);
            // El primero se muestra al llegar (y alguno del principio si crear FRC tardó).
            assert!(ya == (i == 0) || (i < 3 && ya), "solo el primero se muestra al llegar ({i})");
            if i >= 3 {
                let ahora = Instant::now();
                // Lo nuevo nunca queda en el pasado (lo viejo de la cola es del bucle).
                let p = fl
                    .cola
                    .iter()
                    .find(|c| c.tramo == fl.tramo)
                    .expect("lo de este tramo en la cola")
                    .hora;
                assert!(p + Duration::from_millis(1) >= ahora, "{i}: en el pasado");
                let real = fl.cola.back().expect("el real").hora;
                let falta = real.saturating_duration_since(ahora);
                assert!(falta <= Duration::from_millis(45), "{i}: el real en {falta:?}");
            }
            // La misma imagen otra vez (30 fps por una capturadora a 60): se quita.
            let repetida = llegada + Duration::from_millis(16);
            mostradas.extend(mostrar_hasta(&mut fl, &mut gpu, repetida));
            hasta(repetida);
            let otra = barra(200 + 40 * (i % 30) as usize, i * 2 + 1, repetida);
            gpu.subir(&otra).unwrap();
            assert!(!fl.llega(&mut gpu, &otra, mat), "repetida {i}");
            mostradas.extend(mostrar_hasta(
                &mut fl,
                &mut gpu,
                t0 + Duration::from_millis((i + 1) * 33),
            ));
        }
        mostradas.extend(mostrar_hasta(
            &mut fl,
            &mut gpu,
            Instant::now() + Duration::from_secs(1),
        ));
        assert!(fl.intermedias >= 18, "intermedias: {}", fl.intermedias);
        assert!(fl.saltadas <= 1, "saltadas: {}", fl.saltadas);
        // Se alternan intermedia y real.
        let reales = mostradas
            .iter()
            .filter(|(k, _, _)| matches!(k, Toca::Real(_)))
            .count();
        assert!(reales >= 20, "reales: {reales}");
        let fps = fl.fps().unwrap();
        assert!((28.0..32.0).contains(&fps), "{fps}");
        assert_eq!(fl.multiplicador(), 2);
        tiempos.sort();
        eprintln!(
            "llega (CPU): mediana {:?}, peor {:?}; intermedias {}, saltadas {}, retraso {:?}",
            tiempos[tiempos.len() / 2],
            tiempos[tiempos.len() - 1],
            fl.intermedias,
            fl.saltadas,
            fl.compas.retraso()
        );
    }

    /// Lee la imagen BGRA de una vista y devuelve (luma media, centro de la barra clara en x).
    fn medir(gpu: &Gpu, vista: &ID3D11ShaderResourceView) -> (f32, Option<f32>) {
        use windows::Win32::Graphics::Direct3D11::{
            D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_TEXTURE2D_DESC,
            D3D11_USAGE_STAGING, ID3D11Resource, ID3D11Texture2D,
        };
        // SAFETY: recursos de prueba del mismo dispositivo; lectura dentro del mapeo.
        unsafe {
            let recurso: ID3D11Resource = vista.GetResource().unwrap();
            let tex: ID3D11Texture2D = recurso.cast().unwrap();
            let mut d = D3D11_TEXTURE2D_DESC::default();
            tex.GetDesc(&mut d);
            let desc = D3D11_TEXTURE2D_DESC {
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                MiscFlags: 0,
                ..d
            };
            let mut copia = None;
            gpu.disp
                .CreateTexture2D(&desc, None, Some(&mut copia))
                .unwrap();
            let copia = copia.unwrap();
            gpu.ctx.CopyResource(&copia, &tex);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            gpu.ctx
                .Map(&copia, 0, D3D11_MAP_READ, 0, Some(&mut m))
                .unwrap();
            // Fila del medio: luma media de toda la imagen (cada 8 filas) y centro de la barra.
            let (w, h) = (d.Width as usize, d.Height as usize);
            let px = |x: usize, y: usize| {
                let p = m.pData.cast::<u8>().add(y * m.RowPitch as usize + x * 4);
                // BGRA → verde como luma aproximada (la imagen es gris).
                f32::from(*p.add(1))
            };
            let mut suma = 0.0;
            let mut n = 0.0;
            for y in (0..h).step_by(8) {
                for x in (0..w).step_by(8) {
                    suma += px(x, y);
                    n += 1.0;
                }
            }
            let (mut sx, mut cuenta) = (0.0, 0.0);
            for x in 0..w {
                if px(x, h / 2) > 140.0 {
                    sx += x as f32;
                    cuenta += 1.0;
                }
            }
            gpu.ctx.Unmap(&copia, 0);
            (suma / n, (cuenta > 0.0).then(|| sx / cuenta))
        }
    }

    /// Por tramo: (x del real anterior, x del nuevo, centro de la última intermedia, cuántas).
    type Tramos = std::collections::HashMap<u64, (Option<usize>, usize, Option<f32>, u32)>;

    /// Pasa las imágenes mostradas por `medir` y comprueba cada una: ninguna negra, cada
    /// intermedia entre la barra del real anterior y la del nuevo (y en orden, si hay varias), y
    /// cada real en su sitio. `tramos`: por tramo, x del anterior y del nuevo (y lo ya visto).
    fn revisar(
        gpu: &Gpu,
        mostradas: Vec<(Toca, u64, ID3D11ShaderResourceView)>,
        tramos: &mut Tramos,
        malas: &mut Vec<String>,
        centros: &mut Vec<f32>,
    ) -> usize {
        let mut medidas = 0;
        for (k, tramo, vista) in mostradas {
            let (luma, centro) = medir(gpu, &vista);
            medidas += 1;
            let Some((xp, x, ultimo, pos)) = tramos.get_mut(&tramo) else {
                malas.push(format!("{k:?} del tramo {tramo}, que no se mandó"));
                continue;
            };
            if k == Toca::Intermedia {
                *pos += 1;
            }
            if luma < 30.0 || centro.is_none() {
                malas.push(format!("{k:?} n.º {pos}: luma {luma:.0}, barra {centro:?}"));
                continue;
            }
            let c = centro.unwrap();
            match k {
                Toca::Intermedia => {
                    // Sin anterior (la barra volvió al principio): solo que no sea negra.
                    let (Some(xp), x) = (*xp, *x) else {
                        continue;
                    };
                    let (a, b) = (xp as f32 + 60.0, x as f32 + 60.0);
                    if !(a - 4.0..=b + 4.0).contains(&c) {
                        malas.push(format!("intermedia en {c:.0}, entre {a} y {b}"));
                    }
                    if ultimo.is_some_and(|u| c + 2.0 < u) {
                        malas.push(format!("intermedia en {c:.0} después de {ultimo:?}"));
                    }
                    *ultimo = Some(c);
                    centros.push(c - a);
                }
                Toca::Real(_) => {
                    let esperado = *x as f32 + 60.0;
                    if (c - esperado).abs() > 2.0 {
                        malas.push(format!("real en {c:.0}, esperado {esperado}"));
                    }
                    tramos.remove(&tramo);
                }
                Toca::Nada => {}
            }
        }
        medidas
    }

    /// Lo que se muestra con la fluidez nunca sale negro: ni las intermedias ni el real, con una
    /// capturadora a 60 y un juego a 30 (cada imagen dos veces) y a 60 de verdad, con un corte en
    /// medio. La barra de la intermedia queda entre la del anterior y la del nuevo.
    /// `cargo test -p chiaki-captura nunca_negro -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn nunca_negro_en_la_gpu() {
        let mut gpu = Gpu::nueva().expect("D3D11");
        let mut fl = match Fluidez::nueva(&gpu) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("sin AMD en el adaptador por defecto: {e}");
                return;
            }
        };
        let mat = yuv_a_rgb(Matriz::Bt709, Rango::Limitado);
        let espera = Instant::now();
        while !fl.preparado.load(Ordering::Acquire) {
            assert!(espera.elapsed() < Duration::from_secs(30), "no se preparó");
            std::thread::sleep(Duration::from_millis(20));
        }
        fl.hz = Some(165);
        // Fondo 60 en YUY2 limitado ≈ 50 en RGB; la barra 220 ≈ 237.
        let mut seq = 0u64;
        let mut x_prev: Option<usize> = None;
        let (mut medidas, mut malas, mut centros) = (0, Vec::new(), Vec::new());
        let mut tramos = Tramos::new();
        // (fotogramas, ms entre llegadas de la capturadora, repeticiones de cada imagen, corte antes)
        let partes = [
            (16u64, 16u64, 2u64, false),
            (16, 16, 1, false),
            (10, 16, 2, true),
        ];
        let mut t = Instant::now() + Duration::from_millis(5);
        let mut x = 100usize;
        for (n, paso_ms, rep, corte) in partes {
            if corte {
                t += Duration::from_millis(500);
                x_prev = None;
            }
            for _ in 0..n {
                x += 24;
                for r in 0..rep {
                    seq += 1;
                    let mostradas = mostrar_hasta(&mut fl, &mut gpu, t);
                    medidas += revisar(&gpu, mostradas, &mut tramos, &mut malas, &mut centros);
                    hasta(t);
                    let f = barra(x, seq, t);
                    t += Duration::from_millis(paso_ms);
                    gpu.subir(&f).unwrap();
                    let ya = fl.llega(&mut gpu, &f, mat);
                    assert!(fl.fallo.is_none(), "{:?}", fl.detalle);
                    if r > 0 {
                        assert!(!ya && fl.cola.back().is_none_or(|c| c.tramo == fl.tramo));
                        continue;
                    }
                    if ya {
                        // Primero o tras el corte: el real ya, sin intermedias.
                        tramos.insert(fl.tramo, (None, x, None, 0));
                        let vista = gpu.fuente_rgb.clone().expect("algo que mostrar");
                        medidas += revisar(
                            &gpu,
                            vec![(Toca::Real(Instant::now()), fl.tramo, vista)],
                            &mut tramos,
                            &mut malas,
                            &mut centros,
                        );
                    } else {
                        tramos.insert(fl.tramo, (x_prev, x, None, 0));
                    }
                    x_prev = Some(x);
                }
            }
        }
        let mostradas = mostrar_hasta(&mut fl, &mut gpu, Instant::now() + Duration::from_secs(1));
        medidas += revisar(&gpu, mostradas, &mut tramos, &mut malas, &mut centros);
        eprintln!(
            "medidas {medidas}, intermedias {}, saltadas {}, malas {}",
            fl.intermedias,
            fl.saltadas,
            malas.len()
        );
        assert!(fl.intermedias >= 25, "intermedias: {}", fl.intermedias);
        assert!(malas.is_empty(), "{malas:#?}");
    }

    /// Extra: lo mismo con la IA (AMD FSR Frame Generation 4, Radeon RX 9000): a 60 fps (×2),
    /// con un corte, y luego a 30 fps con FreeSync en 165 Hz y ×4 pedido: con FSR FG 4.0.2 queda
    /// en ×2 (solo escribe una por cuadro; si un día da más, tres por tramo, en orden). Nada sale
    /// negro y el real llega a su hora. Usa las DLL de AMD de `AXOLOT_FSR_FG_DIR` (si no están,
    /// las baja a la carpeta de datos de Axolot).
    /// `cargo test -p chiaki-captura ia_en_la_gpu -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn ia_en_la_gpu() {
        let mut gpu = Gpu::nueva().expect("D3D11");
        let mut fl = match Fluidez::nueva_ia(&gpu) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("sin AMD en el adaptador por defecto: {e}");
                return;
            }
        };
        assert!(fl.es_ia());
        let mat = yuv_a_rgb(Matriz::Bt709, Rango::Limitado);
        let espera = Instant::now();
        while !fl.listo() {
            assert!(
                espera.elapsed() < Duration::from_secs(300),
                "no se preparó: {:?}",
                fl.progreso()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        eprintln!("preparada en {:?}", espera.elapsed());
        fl.hz = Some(165);
        let mut t = Instant::now() + Duration::from_millis(5);
        let mut x = 100usize;
        let mut x_prev: Option<usize> = None;
        let (mut malas, mut centros, mut tiempos) = (Vec::new(), Vec::new(), Vec::new());
        let mut tramos = Tramos::new();
        let mut por_tramo = Vec::new();
        for i in 0..110u64 {
            // Sin señal medio segundo a los 20: la primera de después no se interpola.
            let corte = i == 20;
            if corte {
                t += Duration::from_millis(500);
            }
            // Desde los 40: 30 fps, FreeSync y ×4.
            let por4 = i >= 40;
            if i == 40 {
                fl.ajustes.multiplicador = 4;
                fl.vrr = true;
            }
            let antes = fl.intermedias;
            let mostradas = mostrar_hasta(&mut fl, &mut gpu, t);
            revisar(&gpu, mostradas, &mut tramos, &mut malas, &mut centros);
            if i > 45 {
                por_tramo.push(fl.intermedias - antes);
            }
            hasta(t);
            // La barra vuelve al principio antes de salirse de la imagen.
            x = if x > 1500 { 100 } else { x + 24 };
            if x == 100 {
                x_prev = None;
            }
            let f = barra(x, i + 1, t);
            t += Duration::from_millis(if por4 { 33 } else { 16 });
            gpu.subir(&f).unwrap();
            let t1 = Instant::now();
            let ya = fl.llega(&mut gpu, &f, mat);
            tiempos.push(t1.elapsed());
            if let Some(e) = &fl.fallo {
                if fl.fallo_corto.as_deref()
                    == Some(chiaki_i18n::t!("capture.fluidez.ia_corto_rx9000"))
                {
                    eprintln!("sin Radeon RX 9000: {e}");
                    return;
                }
                panic!("{e}: {:?}", fl.detalle);
            }
            if i == 0 || corte {
                assert!(ya, "sin intermedia en {i}");
            }
            if ya {
                tramos.insert(fl.tramo, (None, x, None, 0));
                let vista = gpu.fuente_rgb.clone().unwrap();
                revisar(
                    &gpu,
                    vec![(Toca::Real(Instant::now()), fl.tramo, vista)],
                    &mut tramos,
                    &mut malas,
                    &mut centros,
                );
            } else {
                // Tras volver al principio, el tramo cruza: no se mira su intermedia.
                tramos.insert(fl.tramo, (x_prev, x, None, 0));
            }
            x_prev = Some(x);
        }
        let mostradas = mostrar_hasta(&mut fl, &mut gpu, Instant::now() + Duration::from_secs(1));
        revisar(&gpu, mostradas, &mut tramos, &mut malas, &mut centros);
        tiempos.sort();
        let maximo = match &fl.motor {
            Motor::Ia(m) => m.maximo(),
            Motor::Frc { .. } => 1,
        };
        eprintln!(
            "intermedias {}, saltadas {}, ×{} (FSR FG da {maximo} por cuadro); llega (CPU): \
             mediana {:?}, peor {:?}; intermedias por tramo a 30 fps: {por_tramo:?}",
            fl.intermedias,
            fl.saltadas,
            fl.multiplicador(),
            tiempos[tiempos.len() / 2],
            tiempos[tiempos.len() - 1],
        );
        assert!(fl.intermedias >= 60, "intermedias: {}", fl.intermedias);
        assert!(malas.is_empty(), "{malas:#?}");
        if maximo >= 3 {
            assert_eq!(fl.multiplicador(), 4);
            let tres = por_tramo.iter().filter(|n| **n == 3).count();
            assert!(tres * 10 >= por_tramo.len() * 8, "{por_tramo:?}");
        }
    }

    /// Con 60 fps distintos en un monitor de 60 Hz no caben las intermedias: solo los reales
    /// (nunca negros, al compás) y `sin_margen`. A 165 Hz vuelven solas.
    /// `cargo test -p chiaki-captura sin_hz -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn sin_hz_de_sobra_solo_los_reales() {
        let mut gpu = Gpu::nueva().expect("D3D11");
        let mut fl = match Fluidez::nueva(&gpu) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("sin AMD en el adaptador por defecto: {e}");
                return;
            }
        };
        let mat = yuv_a_rgb(Matriz::Bt709, Rango::Limitado);
        let espera = Instant::now();
        while !fl.preparado.load(Ordering::Acquire) {
            assert!(espera.elapsed() < Duration::from_secs(30), "no se preparó");
            std::thread::sleep(Duration::from_millis(20));
        }
        let mut t = Instant::now() + Duration::from_millis(5);
        let mut malas = Vec::new();
        let mut enviar = |fl: &mut Fluidez, gpu: &mut Gpu, i: u64| {
            let mostradas = mostrar_hasta(fl, gpu, t);
            hasta(t);
            // La barra vuelve al principio antes de salirse de la imagen.
            let x = 100 + 24 * (i % 60) as usize;
            let f = barra(x, i, t);
            t += Duration::from_millis(16);
            gpu.subir(&f).unwrap();
            let ya = fl.llega(gpu, &f, mat);
            assert!(fl.fallo.is_none(), "{:?}", fl.detalle);
            (ya, mostradas)
        };
        fl.hz = Some(60);
        for i in 0..20 {
            let (_, mostradas) = enviar(&mut fl, &mut gpu, i);
            for (k, _, v) in mostradas {
                let (luma, _) = medir(&gpu, &v);
                if luma < 30.0 || !matches!(k, Toca::Real(_)) {
                    malas.push(format!("{i}: {k:?}, luma {luma:.0}"));
                }
            }
        }
        assert!(malas.is_empty(), "{malas:#?}");
        assert!(fl.sin_margen);
        assert_eq!(fl.intermedias, 0);
        // Con la histéresis (1 s de reloj) vuelven tras un segundo seguido.
        fl.hz = Some(165);
        for i in 20..100 {
            enviar(&mut fl, &mut gpu, i);
        }
        assert!(!fl.sin_margen);
        assert!(fl.intermedias >= 8, "intermedias: {}", fl.intermedias);
    }
}
