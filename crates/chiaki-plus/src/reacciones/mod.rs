// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Momentos automáticos: escucha tu micrófono durante la sesión y, cuando te ríes o gritas,
//! guarda un clip solo. Qué suena lo reconoce [`crate::sonidos`] (YAMNet, en esta PC): hablar
//! normal, toser, la música o un golpe no cuentan, y hablar fuerte solo cuenta si es mucho más
//! fuerte que tu voz habitual (ver [`juez`]). Lo que el micrófono oye del juego por los
//! parlantes se descarta ([`eco`]). Espera unos segundos antes de guardar, para que el clip
//! incluya también lo que pasa justo después.
//!
//! El audio se analiza en memoria y no se graba ni se envía a ningún sitio. Si el modelo aún
//! no está (se baja una vez), se espera a que esté.

pub mod eco;
pub mod juez;

use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, sync_channel, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

pub use eco::{oir_juego_f32, oir_juego_i16};
use juez::{Juez, Que, Sensibilidad, Tipo, Ventana};

use crate::sonidos::{self, remuestreo::Remuestreo, Modelo, Oido};

/// Segundos que se espera tras la reacción antes de guardar el clip.
pub const RETRASO: Duration = Duration::from_secs(5);

/// Qué escuchar.
#[derive(Debug, Clone, Copy)]
pub struct Opciones {
    pub que: Que,
    pub sensibilidad: Sensibilidad,
}

/// Un bloque del micrófono, ya en mono.
struct Bloque {
    t: Instant,
    muestras: Vec<f32>,
}

/// Escucha del micrófono en marcha; al soltarla se detiene.
pub struct Reacciones {
    parar: Option<Sender<()>>,
}

impl Reacciones {
    /// Empieza a escuchar el micrófono predeterminado. `al_detectar` se llama [`RETRASO`]
    /// después de cada reacción (desde un hilo propio).
    pub fn iniciar(
        o: Opciones,
        al_detectar: impl Fn(Tipo) + Send + 'static,
    ) -> Result<Reacciones, String> {
        sonidos::preparar();
        let (parar, parado) = channel::<()>();
        let (listo_tx, listo_rx) = channel::<Result<(), String>>();
        std::thread::Builder::new()
            .name("plus-reacciones".into())
            .spawn(move || {
                // Pocos bloques en cola: si el análisis se atrasa, se pierde audio, no memoria.
                let (tx, rx) = sync_channel::<Bloque>(64);
                let (stream, hz) = match abrir_micro(tx) {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = listo_tx.send(Err(e));
                        return;
                    }
                };
                let _ = listo_tx.send(Ok(()));
                eco::ACTIVO.store(true, Ordering::Relaxed);
                escuchar(o, hz, &rx, &parado, &al_detectar);
                eco::ACTIVO.store(false, Ordering::Relaxed);
                drop(stream);
            })
            .map_err(|e| e.to_string())?;
        listo_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "the microphone did not respond".to_owned())??;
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

/// ¿Hay que parar? Espera como mucho `max`.
fn parar(parado: &Receiver<()>, max: Duration) -> bool {
    !matches!(parado.recv_timeout(max), Err(RecvTimeoutError::Timeout))
}

fn escuchar(
    o: Opciones,
    hz: u32,
    rx: &Receiver<Bloque>,
    parado: &Receiver<()>,
    al_detectar: &dyn Fn(Tipo),
) {
    // El modelo: si se está bajando, se espera (mientras tanto el audio se descarta).
    let modelo = loop {
        match sonidos::estado() {
            sonidos::Estado::Listo => match Modelo::cargar(&sonidos::ruta()) {
                Ok(m) => break Arc::new(m),
                Err(e) => {
                    tracing::warn!("plus: automatic moments: the sound model does not load: {e}");
                    return;
                }
            },
            sonidos::Estado::Error(e) => {
                tracing::warn!("plus: automatic moments off: no sound model ({e})");
                return;
            }
            sonidos::Estado::Falta | sonidos::Estado::Bajando => {
                while rx.try_recv().is_ok() {}
                if parar(parado, Duration::from_millis(500)) {
                    return;
                }
            }
        }
    };
    tracing::info!("plus: automatic moments listening ({:?}, {:?})", o.que, o.sensibilidad);
    let mut remuestreo = Remuestreo::nuevo(hz);
    let mut oido = Oido::nuevo(modelo);
    let mut juez = Juez::nuevo(o.que, o.sensibilidad);
    let mut micro = eco::Envolvente::default();
    let mut a16 = Vec::new();
    let mut pendiente: Option<(Instant, Tipo)> = None;
    loop {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(b) => {
                let s: f64 = b.muestras.iter().map(|&m| f64::from(m) * f64::from(m)).sum();
                micro.agregar(b.t, s, b.muestras.len());
                a16.clear();
                remuestreo.empujar(&b.muestras, &mut a16);
                let mut nueva = None;
                oido.oir(&a16, |p, nivel| {
                    if let Some(t) = juez.ventana(Ventana::de(p, nivel), Instant::now()) {
                        nueva = Some(t);
                    }
                });
                if let Some(tipo) = nueva {
                    let es_eco = eco::JUEGO
                        .lock()
                        .map(|j| eco::es_eco(&j, &micro, Instant::now()))
                        .unwrap_or(false);
                    if es_eco {
                        tracing::info!("plus: a {} came from the speakers, ignored", tipo.nombre());
                        juez.descartar();
                        juez.sin_pausa();
                    } else {
                        tracing::info!("plus: reaction detected on the microphone ({})", tipo.nombre());
                        pendiente.get_or_insert((Instant::now() + RETRASO, tipo));
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if pendiente.is_some_and(|(t, _)| Instant::now() >= t) {
            if let Some((_, tipo)) = pendiente.take() {
                al_detectar(tipo);
            }
        }
        if parar(parado, Duration::ZERO) {
            break;
        }
    }
}

/// Abre el micrófono predeterminado; devuelve el stream y su frecuencia.
fn abrir_micro(tx: SyncSender<Bloque>) -> Result<(cpal::Stream, u32), String> {
    let host = cpal::default_host();
    let dev = host
        .default_input_device()
        .ok_or("no default microphone")?;
    let cfg = dev.default_input_config().map_err(|e| e.to_string())?;
    let formato = cfg.sample_format();
    let cfg: cpal::StreamConfig = cfg.into();
    let hz = cfg.sample_rate.0;
    let stream = match formato {
        cpal::SampleFormat::F32 => crear::<f32>(&dev, &cfg, tx),
        cpal::SampleFormat::I16 => crear::<i16>(&dev, &cfg, tx),
        cpal::SampleFormat::I32 => crear::<i32>(&dev, &cfg, tx),
        cpal::SampleFormat::U16 => crear::<u16>(&dev, &cfg, tx),
        f => return Err(format!("unsupported microphone format: {f:?}")),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((stream, hz))
}

fn crear<T>(
    dev: &cpal::Device,
    cfg: &cpal::StreamConfig,
    tx: SyncSender<Bloque>,
) -> Result<cpal::Stream, String>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    let canales = usize::from(cfg.channels.max(1));
    dev.build_input_stream(
        cfg,
        move |datos: &[T], _: &cpal::InputCallbackInfo| {
            let muestras: Vec<f32> = datos
                .chunks_exact(canales)
                .map(|c| {
                    c.iter()
                        .map(|&m| <f32 as cpal::FromSample<T>>::from_sample_(m))
                        .sum::<f32>()
                        / canales as f32
                })
                .collect();
            if !muestras.is_empty() {
                let _ = tx.try_send(Bloque {
                    t: Instant::now(),
                    muestras,
                });
            }
        },
        |e| tracing::warn!("plus: microphone: {e}"),
        None,
    )
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Calibración con audio de verdad: `AXOLOT_YAMNET` (el modelo) y `AXOLOT_REACCIONES_RAW`
    /// (carpeta con `.raw` en f32 mono a 48 kHz). Los que empiezan con `con-` deben dar una
    /// reacción en sensibilidad media; los `sin-`, ninguna en ninguna sensibilidad. `--ignored`.
    #[test]
    #[ignore]
    fn calibracion_con_audio_de_verdad() {
        let modelo = Arc::new(Modelo::cargar(&sonidos::ruta()).expect("AXOLOT_YAMNET"));
        let dir = std::env::var("AXOLOT_REACCIONES_RAW").expect("AXOLOT_REACCIONES_RAW");
        let mut archivos: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "raw"))
            .collect();
        archivos.sort();
        let mut fallas = Vec::new();
        for ruta in archivos {
            let nombre = ruta.file_stem().unwrap().to_string_lossy().into_owned();
            let b = std::fs::read(&ruta).unwrap();
            let muestras: Vec<f32> = b.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect();
            let mut linea = format!("{nombre:>18}:");
            for sens in [Sensibilidad::Baja, Sensibilidad::Media, Sensibilidad::Alta] {
                let mut r = Remuestreo::nuevo(48_000);
                let mut oido = Oido::nuevo(modelo.clone());
                let mut juez = Juez::nuevo(Que::Todo, sens);
                let mut a16 = Vec::new();
                for bloque in muestras.chunks(480) {
                    r.empujar(bloque, &mut a16);
                }
                let t0 = Instant::now();
                let mut n = 0u32;
                let mut hallados = Vec::new();
                let mut vistas: Vec<Ventana> = Vec::new();
                let detalle = std::env::var_os("AXOLOT_REACCIONES_DETALLE").is_some();
                oido.oir(&a16, |p, nivel| {
                    n += 1;
                    let t = t0 + Duration::from_millis(480 * u64::from(n));
                    let w = Ventana::de(p, nivel);
                    vistas.push(w);
                    if let Some(tipo) = juez.ventana(w, t) {
                        hallados.push(format!("{}@{:.1}s", tipo.nombre(), 0.48 * f64::from(n)));
                        if detalle {
                            for (k, x) in vistas.iter().enumerate().rev().take(3) {
                                println!(
                                    "    {nombre} {sens:?} #{k}: risa {:.2} grito {:.2} voz {:.2} nivel {:.1} (tu voz {:?})",
                                    x.risa, x.grito, x.voz, x.nivel_db, juez.voz_db()
                                );
                            }
                        }
                    }
                });
                linea += &format!("  {sens:?}: {:<22}", hallados.join(","));
                if nombre.starts_with("sin-") && !hallados.is_empty() {
                    fallas.push(format!("{nombre} {sens:?}"));
                }
                if nombre.starts_with("con-") && sens == Sensibilidad::Media && hallados.is_empty() {
                    fallas.push(format!("{nombre} {sens:?} (nada)"));
                }
            }
            println!("{linea}");
        }
        assert!(fallas.is_empty(), "{fallas:?}");
    }
}
