// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Momentos automáticos: escucha tu micrófono y, cuando reaccionas fuerte (grito, risa,
//! celebración) muy por encima de tu volumen normal, guarda un clip solo. Espera unos
//! segundos antes de guardarlo para que el clip incluya también lo que pasa justo después.
//! El audio se analiza en memoria (solo el volumen) y no se graba ni se envía a ningún sitio.

use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

/// Segundos que se espera tras la reacción antes de guardar el clip.
pub const RETRASO: Duration = Duration::from_secs(5);
/// Mínimo entre dos clips automáticos.
pub const PAUSA: Duration = Duration::from_secs(45);

/// Detector de reacciones sobre el nivel (dBFS) de bloques de audio. Sin E/S: se prueba solo.
#[derive(Debug, Clone)]
pub struct Detector {
    /// Cuántos dB por encima de tu volumen habitual cuenta como reacción.
    pub margen_db: f32,
    /// Nivel mínimo absoluto (evita disparar con un micro muy bajo y ruido).
    pub minimo_db: f32,
    /// Tiempo fuerte necesario (acumulado, con olvido) para disparar.
    pub necesario: Duration,
    piso_db: f32,
    fuerte: Duration,
    ultimo_disparo: Option<Instant>,
}

impl Detector {
    pub fn nuevo(margen_db: f32) -> Detector {
        Detector {
            margen_db,
            minimo_db: -26.0,
            necesario: Duration::from_millis(450),
            piso_db: -50.0,
            fuerte: Duration::ZERO,
            ultimo_disparo: None,
        }
    }

    pub fn piso_db(&self) -> f32 {
        self.piso_db
    }

    /// Un bloque de `dur` con nivel `db`. Devuelve `true` si es una reacción.
    pub fn paso(&mut self, db: f32, dur: Duration, ahora: Instant) -> bool {
        let db = if db.is_finite() { db.max(-90.0) } else { -90.0 };
        let umbral = (self.piso_db + self.margen_db).max(self.minimo_db);
        let s = dur.as_secs_f32();
        if db >= umbral {
            self.fuerte += dur;
        } else {
            // Olvido: el tiempo fuerte se descuenta al doble de velocidad.
            self.fuerte = self.fuerte.saturating_sub(dur * 2);
            // El piso sigue tu voz normal: sube despacio (~8 s) y baja rápido (~1 s).
            let tau = if db > self.piso_db { 8.0 } else { 1.0 };
            let k = (s / tau).min(1.0);
            self.piso_db += (db - self.piso_db) * k;
        }
        let en_pausa = self
            .ultimo_disparo
            .is_some_and(|t| ahora.duration_since(t) < PAUSA);
        if self.fuerte >= self.necesario && !en_pausa {
            self.fuerte = Duration::ZERO;
            self.ultimo_disparo = Some(ahora);
            return true;
        }
        false
    }
}

/// dBFS de un bloque de muestras en [-1, 1].
pub fn nivel_db(muestras: impl Iterator<Item = f32>) -> f32 {
    let (mut suma, mut n) = (0.0f64, 0u64);
    for m in muestras {
        suma += f64::from(m) * f64::from(m);
        n += 1;
    }
    if n == 0 || suma <= 0.0 {
        return -90.0;
    }
    (10.0 * (suma / n as f64).log10()) as f32
}

/// Escucha del micrófono en marcha; al soltarla se detiene.
pub struct Reacciones {
    parar: Option<Sender<()>>,
}

impl Reacciones {
    /// Empieza a escuchar el micrófono predeterminado de Windows. `al_detectar` se llama
    /// `RETRASO` después de cada reacción (desde un hilo propio).
    pub fn iniciar(
        margen_db: f32,
        al_detectar: impl Fn() + Send + 'static,
    ) -> Result<Reacciones, String> {
        let (parar, parado) = channel::<()>();
        let (listo_tx, listo_rx) = channel::<Result<(), String>>();
        std::thread::Builder::new()
            .name("plus-reacciones".into())
            .spawn(move || {
                let (avisar, avisos) = channel::<Instant>();
                let stream = match abrir_micro(margen_db, avisar) {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = listo_tx.send(Err(e));
                        return;
                    }
                };
                let _ = listo_tx.send(Ok(()));
                let mut pendiente: Option<Instant> = None;
                loop {
                    match parado.recv_timeout(Duration::from_millis(200)) {
                        Ok(()) | Err(RecvTimeoutError::Disconnected) => break,
                        Err(RecvTimeoutError::Timeout) => {}
                    }
                    if let Some(t) = avisos.try_iter().last() {
                        tracing::info!("plus: reacción detectada en el micrófono");
                        pendiente.get_or_insert(t + RETRASO);
                    }
                    if pendiente.is_some_and(|t| Instant::now() >= t) {
                        pendiente = None;
                        al_detectar();
                    }
                }
                drop(stream);
            })
            .map_err(|e| e.to_string())?;
        listo_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "el micrófono no respondió".to_owned())??;
        Ok(Reacciones { parar: Some(parar) })
    }
}

impl Drop for Reacciones {
    fn drop(&mut self) {
        if let Some(p) = self.parar.take() {
            let _ = p.send(());
        }
    }
}

fn abrir_micro(margen_db: f32, avisar: Sender<Instant>) -> Result<cpal::Stream, String> {
    let host = cpal::default_host();
    let dev = host
        .default_input_device()
        .ok_or("no hay micrófono predeterminado")?;
    let cfg = dev.default_input_config().map_err(|e| e.to_string())?;
    let formato = cfg.sample_format();
    let cfg: cpal::StreamConfig = cfg.into();
    let stream = match formato {
        cpal::SampleFormat::F32 => crear::<f32>(&dev, &cfg, margen_db, avisar),
        cpal::SampleFormat::I16 => crear::<i16>(&dev, &cfg, margen_db, avisar),
        cpal::SampleFormat::I32 => crear::<i32>(&dev, &cfg, margen_db, avisar),
        cpal::SampleFormat::U16 => crear::<u16>(&dev, &cfg, margen_db, avisar),
        f => return Err(format!("formato de micrófono no soportado: {f:?}")),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(stream)
}

fn crear<T>(
    dev: &cpal::Device,
    cfg: &cpal::StreamConfig,
    margen_db: f32,
    avisar: Sender<Instant>,
) -> Result<cpal::Stream, String>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    let canales = usize::from(cfg.channels.max(1));
    let hz = cfg.sample_rate.0.max(1);
    let mut det = Detector::nuevo(margen_db);
    dev.build_input_stream(
        cfg,
        move |datos: &[T], _: &cpal::InputCallbackInfo| {
            let marcos = datos.len() / canales;
            if marcos == 0 {
                return;
            }
            let db = nivel_db(
                datos
                    .iter()
                    .map(|&m| <f32 as cpal::FromSample<T>>::from_sample_(m)),
            );
            let dur = Duration::from_secs_f64(marcos as f64 / f64::from(hz));
            if det.paso(db, dur, Instant::now()) {
                let _ = avisar.send(Instant::now());
            }
        },
        |e| tracing::warn!("plus: micrófono: {e}"),
        None,
    )
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLOQUE: Duration = Duration::from_millis(10);

    /// Alimenta `ms` milisegundos a `db` y cuenta los disparos.
    fn alimentar(d: &mut Detector, t: &mut Instant, db: f32, ms: u64) -> u32 {
        let mut n = 0;
        for _ in 0..ms / 10 {
            *t += BLOQUE;
            n += u32::from(d.paso(db, BLOQUE, *t));
        }
        n
    }

    #[test]
    fn hablar_normal_no_dispara_y_gritar_si() {
        let mut d = Detector::nuevo(18.0);
        let mut t = Instant::now();
        // 20 s de conversación: alterna voz (-35 dB) y pausas (-55 dB).
        for _ in 0..20 {
            assert_eq!(alimentar(&mut d, &mut t, -35.0, 600), 0);
            assert_eq!(alimentar(&mut d, &mut t, -55.0, 400), 0);
        }
        assert!(
            d.piso_db() < -36.0,
            "el piso sigue la voz normal: {}",
            d.piso_db()
        );
        // Un golpe corto (100 ms) no basta.
        assert_eq!(alimentar(&mut d, &mut t, -10.0, 100), 0);
        assert_eq!(alimentar(&mut d, &mut t, -50.0, 500), 0);
        // Un grito de 1 s sí, una sola vez.
        assert_eq!(alimentar(&mut d, &mut t, -8.0, 1000), 1);
        // Otro grito enseguida: en pausa.
        assert_eq!(alimentar(&mut d, &mut t, -50.0, 5000), 0);
        assert_eq!(alimentar(&mut d, &mut t, -8.0, 1000), 0);
        // Pasada la pausa vuelve a disparar.
        alimentar(&mut d, &mut t, -50.0, 45_000);
        assert_eq!(alimentar(&mut d, &mut t, -8.0, 1000), 1);
    }

    #[test]
    fn micro_bajo_no_dispara_con_ruido() {
        let mut d = Detector::nuevo(18.0);
        let mut t = Instant::now();
        alimentar(&mut d, &mut t, -80.0, 10_000);
        // 20 dB sobre el piso pero por debajo del mínimo absoluto.
        assert_eq!(alimentar(&mut d, &mut t, -40.0, 2000), 0);
    }

    #[test]
    fn calcula_el_nivel() {
        assert_eq!(nivel_db(std::iter::empty()), -90.0);
        assert_eq!(nivel_db([0.0f32; 4].into_iter()), -90.0);
        assert!((nivel_db([1.0f32, -1.0].into_iter())).abs() < 1e-4);
        assert!((nivel_db([0.1f32; 8].into_iter()) + 20.0).abs() < 1e-3);
    }
}
