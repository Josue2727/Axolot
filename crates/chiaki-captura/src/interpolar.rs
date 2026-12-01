// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Fluidez AMD: imágenes intermedias con AMF FRC entre los fotogramas de la capturadora (idea
//! de Veyra-NRVideo). Por cada fotograma distinto que llega:
//!
//! 1. se convierte a RGB en la GPU ([`Gpu::a_rgb`]) y se envía a FRC;
//! 2. se muestra ya la intermedia entre el anterior y este;
//! 3. y este, medio intervalo después ([`Ritmo`]), con un temporizador de alta resolución.
//!
//! Las imágenes repetidas (juegos a 30 fps por una capturadora a 60) se quitan antes
//! ([`fluidez::repetido`]). El retraso extra es medio fotograma más ~2 ms de GPU. Solo en GPUs
//! AMD con el driver Adrenalin (amfrt64.dll); en las demás [`Fluidez::nueva`] lo explica.
//!
//! Las intermedias solo se muestran si caben en el monitor ([`chiaki_amf::ritmo::cabe`]: a
//! 60 fps hacen falta ~108 Hz). Si no, se ve el video normal y el menú dice «Faltan Hz».
//!
//! Extra: con el motor de IA ([`Fluidez::nueva_ia`], `crate::fluidez_ia`) la intermedia la
//! genera AMD FSR Frame Generation 4 en vez de FRC; todo lo demás es igual.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Graphics::Direct3D11::ID3D11ShaderResourceView;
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
use crate::fluidez::{Paso, Ritmo, muestra, repetido};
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

/// Una intermedia recién hecha, antes de decidir si se muestra.
enum Hecha {
    Frc(chiaki_amf::Textura),
    Ia(ID3D11ShaderResourceView),
}

pub struct Fluidez {
    motor: Motor,
    ritmo: Ritmo,
    /// Extra: «caben las intermedias» firme (sin prender y apagar por una ráfaga).
    caben: chiaki_amf::ritmo::Histeresis,
    previa: Vec<u8>,
    actual: Vec<u8>,
    /// Fotograma real que se muestra a su hora, tras la intermedia.
    pendiente: Option<(Instant, ID3D11ShaderResourceView)>,
    /// Intermedias mostradas (para las estadísticas).
    pub intermedias: u64,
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
}

/// Cada cuánto se vuelven a mirar los Hz del monitor.
const REPASO_HZ: Duration = Duration::from_secs(2);

/// Hz del modo actual de un monitor (`None` si Windows no lo dice).
fn hz_de(mon: HMONITOR) -> Option<u32> {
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
        (modo.dmDisplayFrequency > 1).then_some(modo.dmDisplayFrequency)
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
        Ok(Fluidez {
            motor: Motor::Frc { amf, frc: None },
            ritmo: Ritmo::default(),
            caben: Default::default(),
            previa: Vec::new(),
            actual: Vec::new(),
            pendiente: None,
            intermedias: 0,
            fallo: None,
            fallo_corto: None,
            detalle: None,
            preparado: {
                let listo = Arc::new(AtomicBool::new(false));
                calentar(listo.clone(), gpu.tam_video().unwrap_or((1920, 1080)));
                listo
            },
            hz: None,
            visto: None,
            sin_margen: false,
        })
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
        Ok(Fluidez {
            motor: Motor::Ia(Box::new(MotorIa::nuevo(
                gpu.tam_video().unwrap_or((1920, 1080)),
            ))),
            ritmo: Ritmo::default(),
            caben: Default::default(),
            previa: Vec::new(),
            actual: Vec::new(),
            pendiente: None,
            intermedias: 0,
            fallo: None,
            fallo_corto: None,
            detalle: None,
            preparado: Arc::new(AtomicBool::new(true)),
            hz: None,
            visto: None,
            sin_margen: false,
        })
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

    /// Fotograma nuevo, ya subido a la GPU. Deja en `gpu.fuente_rgb` lo que hay que mostrar
    /// ahora y devuelve si hay que presentar (no, si era una imagen repetida).
    pub fn llega(&mut self, gpu: &mut Gpu, f: &Fotograma, matriz: [[f32; 4]; 3]) -> bool {
        let (w, h) = (f.ancho as usize, f.alto as usize);
        muestra(&f.datos, f.sub, w, h, &mut self.actual);
        if repetido(&self.previa, &self.actual) {
            return false;
        }
        std::mem::swap(&mut self.previa, &mut self.actual);
        let paso = self.ritmo.llega(f.llegada);
        let Some((tex, real)) = gpu.a_rgb(matriz) else {
            return true;
        };
        // Lo que se muestre ahora reemplaza al real que quedara pendiente.
        self.pendiente = None;
        gpu.fuente_rgb = Some(real.clone());
        if self.fallo.is_some() {
            return true;
        }
        let hecha = match &mut self.motor {
            Motor::Frc { amf, frc } => {
                let tam = (f.ancho, f.alto);
                if frc.as_ref().is_none_or(|(_, t)| *t != tam) {
                    if !self.preparado.load(Ordering::Acquire) {
                        // Todavía compilando los shaders: el video sigue sin intermedias.
                        return true;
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
                        }
                        Err(e) => {
                            tracing::warn!("capture: FRC did not start: {e}");
                            self.detalle = Some(format!("Frc::nuevo: {e}"));
                            self.fallo = Some(chiaki_i18n::t!("capture.fluidez.fallo").to_owned());
                            return true;
                        }
                    }
                }
                let Some((frc, _)) = frc.as_mut() else {
                    return true;
                };
                if paso == Paso::Reinicio {
                    frc.reiniciar();
                }
                // SAFETY: textura BGRA del mismo dispositivo, del tamaño de FRC, ya sin enlazar
                // como destino (ver `Gpu::a_rgb`); mismo hilo.
                let enviado = unsafe { frc.enviar(tex.as_raw()) };
                // Se recoge siempre la salida (si no, la cola de AMF se llena).
                match enviado.and_then(|()| frc.intermedio()) {
                    Ok(t) => t.map(Hecha::Frc),
                    Err(e) => {
                        tracing::warn!("capture: FRC failed: {e}");
                        self.detalle = Some(format!("Frc: {e}"));
                        self.fallo = Some(chiaki_i18n::t!("capture.fluidez.fallo").to_owned());
                        None
                    }
                }
            }
            Motor::Ia(m) => {
                let delta_ms = match paso {
                    Paso::Interpolar { mitad } => mitad.as_secs_f32() * 2000.0,
                    Paso::Reinicio => 1000.0 / 60.0,
                };
                match m.procesar(gpu, &tex, f, paso == Paso::Reinicio, delta_ms) {
                    Salida::Intermedia(v) => Some(Hecha::Ia(v)),
                    Salida::Nada => None,
                    Salida::Fallo(motivo, detalle) => {
                        tracing::warn!("capture: AMD frame generation failed: {detalle}");
                        self.detalle = Some(detalle);
                        self.fallo = Some(motivo.largo());
                        self.fallo_corto = Some(motivo.corto());
                        None
                    }
                }
            }
        };
        if let (Some(t), Paso::Interpolar { mitad }) = (hecha, paso) {
            // FRC sigue recibiendo todo (así vuelve al instante si cambia de monitor), pero
            // sin Hz de sobra se muestra solo el real.
            let cabe = self
                .caben
                .decidir(chiaki_amf::ritmo::cabe(self.hz, self.ritmo.fps()), Instant::now());
            if cabe == self.sin_margen {
                tracing::info!(
                    "capture: AMD frame interpolation {} ({:?} Hz, {:.0?} fps)",
                    if cabe {
                        "shown"
                    } else {
                        "paused: monitor Hz too low"
                    },
                    self.hz,
                    self.ritmo.fps()
                );
            }
            self.sin_margen = !cabe;
            // Sin lugar, queda solo el real (ya está en `gpu.fuente_rgb`).
            if cabe {
                let vista = match t {
                    // SAFETY: textura viva mientras `t`; se copia a una propia antes de
                    // soltarla.
                    Hecha::Frc(t) => unsafe { gpu.copiar_raw(t.as_raw()) },
                    // La de FSR FG es suya y queda hasta el próximo fotograma distinto: se
                    // dibuja tal cual (el orden en la GPU lo da la fence del puente).
                    Hecha::Ia(v) => Some(v),
                };
                match vista {
                    Some(v) => {
                        gpu.fuente_rgb = Some(v);
                        self.intermedias += 1;
                        self.pendiente = Some((Instant::now() + mitad, real));
                    }
                    None => tracing::debug!(
                        "capture: FRC output does not match the video size or format"
                    ),
                }
            }
        }
        // AMF deja su estado (shaders y enlaces de cómputo) en el contexto inmediato; cada
        // pasada del visor pone el suyo desde cero.
        // SAFETY: contexto inmediato del visor, en su hilo.
        unsafe { gpu.ctx.ClearState() };
        true
    }

    /// Cuándo hay que mostrar el fotograma real pendiente.
    pub fn proximo(&self) -> Option<Instant> {
        self.pendiente.as_ref().map(|(t, _)| *t)
    }

    /// Si ya toca, pone el fotograma real pendiente y devuelve `true` (hay que presentar).
    pub fn toca(&mut self, gpu: &mut Gpu, ahora: Instant) -> bool {
        match &self.pendiente {
            Some((t, _)) if *t <= ahora => {
                let (_, v) = self.pendiente.take().unwrap();
                gpu.fuente_rgb = Some(v);
                true
            }
            _ => false,
        }
    }

    /// Fotogramas distintos por segundo que llegan (para el menú: «30 → 60»).
    pub fn fps(&self) -> Option<f64> {
        self.ritmo.fps()
    }

    /// Corte (sin señal, cambio de modo): lo siguiente no se interpola con lo anterior.
    pub fn reiniciar(&mut self) {
        self.ritmo.reiniciar();
        self.previa.clear();
        self.pendiente = None;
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
            "capture: AMD frame interpolation ({}) off after {} intermediate frames",
            match &self.motor {
                Motor::Frc { .. } => "FRC".to_owned(),
                Motor::Ia(m) => format!("FSR FG {}", m.version().unwrap_or("?")),
            },
            self.intermedias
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

    /// Camino completo en la GPU AMD: repetidas fuera, intermedia ya y el real a mitad de
    /// intervalo. `cargo test -p chiaki-captura fluidez_en_la_gpu -- --ignored --nocapture`.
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
        let t0 = Instant::now();
        let mut tiempos = Vec::new();
        let mut mitades = Vec::new();
        for i in 0..12u64 {
            let llegada = t0 + Duration::from_millis(i * 33);
            let f = barra(200 + 40 * i as usize, i * 2, llegada);
            gpu.subir(&f).unwrap();
            let t = Instant::now();
            assert!(fl.llega(&mut gpu, &f, mat), "fotograma {i} distinto");
            tiempos.push(t.elapsed());
            assert!(fl.fallo.is_none(), "{:?}", fl.detalle);
            // El real se muestra medio intervalo (~16 ms a 30 fps) después de la intermedia.
            if let Some(p) = fl.proximo() {
                let falta = p.saturating_duration_since(Instant::now());
                assert!(falta <= Duration::from_millis(17), "{falta:?}");
                mitades.push(falta);
            }
            // La misma imagen otra vez (30 fps por una capturadora a 60): se quita.
            let mut otra = barra(200 + 40 * i as usize, i * 2 + 1, llegada);
            otra.llegada = llegada + Duration::from_millis(16);
            gpu.subir(&otra).unwrap();
            assert!(!fl.llega(&mut gpu, &otra, mat), "repetida {i}");
        }
        assert!(fl.intermedias >= 8, "intermedias: {}", fl.intermedias);
        assert!(mitades.len() >= 8, "reales pendientes: {}", mitades.len());
        let p = fl.proximo().expect("real pendiente");
        assert!(!fl.toca(&mut gpu, p - Duration::from_millis(1)));
        assert!(fl.toca(&mut gpu, p));
        assert!(fl.proximo().is_none());
        let fps = fl.fps().unwrap();
        assert!((28.0..32.0).contains(&fps), "{fps}");
        tiempos.sort();
        eprintln!(
            "llega (CPU, sin la primera): mediana {:?}, peor {:?}; intermedias {}",
            tiempos[tiempos.len() / 2],
            tiempos[tiempos.len() - 1],
            fl.intermedias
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

    /// Lo que se muestra con la fluidez nunca sale negro: ni la intermedia ni el real, con una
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
        // Fondo 60 en YUY2 limitado ≈ 50 en RGB; la barra 220 ≈ 237.
        let t0 = Instant::now();
        let mut seq = 0u64;
        let mut x_prev: Option<usize> = None;
        let (mut medidas, mut malas) = (0, Vec::new());
        // (fotogramas, ms entre llegadas de la capturadora, repeticiones de cada imagen, corte antes)
        let tramos = [
            (16u64, 16u64, 2u64, false),
            (16, 16, 1, false),
            (10, 16, 2, true),
        ];
        let mut ms = 0u64;
        let mut x = 100usize;
        for (n, paso_ms, rep, corte) in tramos {
            if corte {
                ms += 500;
                x_prev = None;
            }
            for _ in 0..n {
                x += 24;
                for r in 0..rep {
                    seq += 1;
                    let f = barra(x, seq, t0 + Duration::from_millis(ms));
                    ms += paso_ms;
                    gpu.subir(&f).unwrap();
                    let nuevo = fl.llega(&mut gpu, &f, mat);
                    assert_eq!(nuevo, r == 0, "fotograma {seq}");
                    if !nuevo {
                        continue;
                    }
                    assert!(fl.fallo.is_none(), "{:?}", fl.detalle);
                    let vista = gpu.fuente_rgb.clone().expect("algo que mostrar");
                    let (luma, centro) = medir(&gpu, &vista);
                    medidas += 1;
                    let intermedia = fl.proximo().is_some();
                    if luma < 30.0 || centro.is_none() {
                        malas.push(format!(
                            "seq {seq}: luma {luma:.0}, barra {centro:?}, intermedia {intermedia}"
                        ));
                    } else if let (true, Some(c), Some(xp)) = (intermedia, centro, x_prev) {
                        // Centro de la barra (120 px de ancho): entre el anterior y el nuevo.
                        let (a, b) = (xp as f32 + 60.0, x as f32 + 60.0);
                        if !(a - 4.0..=b + 4.0).contains(&c) {
                            malas.push(format!("seq {seq}: intermedia en {c:.0}, entre {a} y {b}"));
                        }
                    }
                    // El real, a su hora.
                    if let Some(p) = fl.proximo() {
                        assert!(fl.toca(&mut gpu, p));
                        let (luma, centro) = medir(&gpu, gpu.fuente_rgb.as_ref().unwrap());
                        medidas += 1;
                        let esperado = x as f32 + 60.0;
                        if luma < 30.0 || centro.is_none_or(|c| (c - esperado).abs() > 2.0) {
                            malas.push(format!(
                                "seq {seq} (real): luma {luma:.0}, barra {centro:?}, esperado {esperado}"
                            ));
                        }
                    }
                    x_prev = Some(x);
                }
            }
        }
        eprintln!(
            "medidas {medidas}, intermedias {}, malas {}",
            fl.intermedias,
            malas.len()
        );
        assert!(fl.intermedias >= 25, "intermedias: {}", fl.intermedias);
        assert!(malas.is_empty(), "{malas:#?}");
    }

    /// Extra: lo mismo con la IA (AMD FSR Frame Generation 4, Radeon RX 9000) a 60 fps: la
    /// intermedia queda entre el anterior y el nuevo, nada sale negro, tras un corte no hay
    /// intermedia y el real llega a su hora. Usa las DLL de AMD de `AXOLOT_FSR_FG_DIR` (si no
    /// están, las baja a la carpeta de datos de Axolot).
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
        let t0 = Instant::now();
        let (mut ms, mut x) = (0u64, 100usize);
        let mut x_prev: Option<usize> = None;
        let (mut malas, mut centros, mut tiempos) = (Vec::new(), Vec::new(), Vec::new());
        for i in 0..40u64 {
            // Sin señal medio segundo a la mitad: la primera de después no se interpola.
            let corte = i == 20;
            if corte {
                ms += 500;
            }
            x += 24;
            let f = barra(x, i + 1, t0 + Duration::from_millis(ms));
            ms += 16;
            gpu.subir(&f).unwrap();
            let t = Instant::now();
            assert!(fl.llega(&mut gpu, &f, mat), "fotograma {i} distinto");
            tiempos.push(t.elapsed());
            if let Some(e) = &fl.fallo {
                if fl.fallo_corto.as_deref()
                    == Some(chiaki_i18n::t!("capture.fluidez.ia_corto_rx9000"))
                {
                    eprintln!("sin Radeon RX 9000: {e}");
                    return;
                }
                panic!("{e}: {:?}", fl.detalle);
            }
            let intermedia = fl.proximo().is_some();
            if i == 0 || corte {
                assert!(!intermedia, "sin intermedia en {i}");
            }
            if let (true, Some(xp)) = (intermedia, x_prev) {
                let (luma, centro) = medir(&gpu, gpu.fuente_rgb.as_ref().unwrap());
                let (a, b) = (xp as f32 + 60.0, x as f32 + 60.0);
                centros.push(centro.map(|c| c - a));
                if luma < 30.0 || !centro.is_some_and(|c| (a - 4.0..=b + 4.0).contains(&c)) {
                    malas.push(format!("{i}: luma {luma:.0}, barra {centro:?}, entre {a} y {b}"));
                }
                let p = fl.proximo().unwrap();
                assert!(fl.toca(&mut gpu, p));
            }
            let (luma, centro) = medir(&gpu, gpu.fuente_rgb.as_ref().unwrap());
            let esperado = x as f32 + 60.0;
            if luma < 30.0 || centro.is_none_or(|c| (c - esperado).abs() > 2.0) {
                malas.push(format!(
                    "{i} (real): luma {luma:.0}, barra {centro:?}, esperado {esperado}"
                ));
            }
            x_prev = Some(x);
        }
        tiempos.sort();
        eprintln!(
            "intermedias {}; llega (CPU): mediana {:?}, peor {:?}; barra de la intermedia (0 = \
             anterior, 24 = nuevo): {centros:?}",
            fl.intermedias,
            tiempos[tiempos.len() / 2],
            tiempos[tiempos.len() - 1],
        );
        assert!(fl.intermedias >= 30, "intermedias: {}", fl.intermedias);
        assert!(malas.is_empty(), "{malas:#?}");
    }

    /// Con 60 fps distintos en un monitor de 60 Hz no caben las intermedias: solo los reales
    /// (nunca negros) y `sin_margen`. A 165 Hz vuelven solas.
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
        let t0 = Instant::now();
        let enviar = |fl: &mut Fluidez, gpu: &mut Gpu, i: u64| {
            // La barra vuelve al principio antes de salirse de la imagen.
            let x = 100 + 24 * (i % 70) as usize;
            let f = barra(x, i, t0 + Duration::from_millis(16 * i));
            gpu.subir(&f).unwrap();
            assert!(fl.llega(gpu, &f, mat));
            assert!(fl.fallo.is_none(), "{:?}", fl.detalle);
            x
        };
        fl.hz = Some(60);
        for i in 0..20 {
            let x = enviar(&mut fl, &mut gpu, i);
            assert!(fl.proximo().is_none(), "sin intermedia pendiente ({i})");
            let (luma, centro) = medir(&gpu, gpu.fuente_rgb.as_ref().unwrap());
            let esperado = x as f32 + 60.0;
            assert!(luma > 30.0, "negro en {i}");
            assert!(
                centro.is_some_and(|c| (c - esperado).abs() <= 2.0),
                "{i}: {centro:?}"
            );
        }
        assert!(fl.sin_margen);
        assert_eq!(fl.intermedias, 0);
        // Con la histéresis (`Histeresis`, 1 s de reloj) vuelven tras un segundo seguido.
        fl.hz = Some(165);
        for i in 20..100 {
            enviar(&mut fl, &mut gpu, i);
            std::thread::sleep(Duration::from_millis(16));
        }
        assert!(!fl.sin_margen);
        assert!(fl.intermedias >= 8, "intermedias: {}", fl.intermedias);
    }
}
