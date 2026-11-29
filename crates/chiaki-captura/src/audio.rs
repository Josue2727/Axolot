// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Hilo de audio: lleva el sonido de la capturadora (entrada USB) a la salida predeterminada de
//! Windows con WASAPI compartido, manteniendo como mucho ~40 ms en cola. Si cambias de salida
//! (p. ej. conectas los audífonos Bluetooth) la sigue sola.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_E_DEVICE_INVALIDATED, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, IAudioCaptureClient, IAudioClient, IAudioRenderClient,
    IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX, eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize,
};
use windows::Win32::System::Threading::{
    AvSetMmThreadCharacteristicsW, CreateEventW, WaitForSingleObject,
};
use windows::core::{HSTRING, w};

use super::{Compartido, bloquear};

/// Máximo de audio en cola hacia la salida: más que esto se descarta para no acumular retraso.
pub const COLA_MAX_MS: u32 = 40;

/// ¿Caben `nuevos` fotogramas de audio sin pasar del tope de cola?
pub fn cabe(en_cola: u32, nuevos: u32, tope: u32) -> bool {
    en_cola.saturating_add(nuevos) <= tope
}

/// Fotogramas de audio equivalentes a `ms` a `tasa` Hz.
pub fn fotogramas_en(ms: u32, tasa: u32) -> u32 {
    (u64::from(tasa) * u64::from(ms) / 1000) as u32
}

struct Salida {
    cliente: IAudioClient,
    render: IAudioRenderClient,
    id: String,
    capacidad: u32,
}

fn id_salida_predeterminada(en: &IMMDeviceEnumerator) -> Option<String> {
    // SAFETY: la cadena devuelta se libera con CoTaskMemFree.
    unsafe {
        let d = en.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let p = d.GetId().ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

fn abrir_salida(
    en: &IMMDeviceEnumerator,
    fmt: *const WAVEFORMATEX,
) -> windows::core::Result<Salida> {
    // SAFETY: `fmt` es el formato de la entrada (válido mientras dure la captura).
    unsafe {
        let d = en.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let p = d.GetId()?;
        let id = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        let cliente: IAudioClient = d.Activate(CLSCTX_ALL, None)?;
        // Windows convierte formato y frecuencia si la salida usa otros (AUTOCONVERTPCM).
        cliente.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            600_000, // 60 ms de búfer (unidades de 100 ns)
            0,
            fmt,
            None,
        )?;
        let render: IAudioRenderClient = cliente.GetService()?;
        let capacidad = cliente.GetBufferSize()?;
        // Colchón de 10 ms de silencio para que el primer paquete no llegue tarde.
        let colchon = fotogramas_en(10, (*fmt).nSamplesPerSec).min(capacidad);
        if colchon > 0 {
            render.GetBuffer(colchon)?;
            render.ReleaseBuffer(colchon, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)?;
        }
        cliente.Start()?;
        // Extra: «Axolot» y su icono en el mezclador de volumen de Windows.
        chiaki_media::audio::sesion::nombrar();
        Ok(Salida {
            cliente,
            render,
            id,
            capacidad,
        })
    }
}

struct Pasada {
    descartados: u64,
    copiados: u64,
    tasa: u32,
}

/// Pasa audio de la entrada `id` a la salida predeterminada hasta que cambie la entrada o se pare.
fn pasar(
    en: &IMMDeviceEnumerator,
    id: &str,
    c: &Compartido,
    evento: HANDLE,
) -> windows::core::Result<Pasada> {
    let mut stats = Pasada {
        descartados: 0,
        copiados: 0,
        tasa: 48_000,
    };
    // SAFETY: objetos COM válidos; `fmt` se libera al final; cada GetBuffer se empareja con su
    // ReleaseBuffer y se copian exactamente fotogramas × nBlockAlign bytes.
    unsafe {
        let d = en.GetDevice(&HSTRING::from(id))?;
        let cap: IAudioClient = d.Activate(CLSCTX_ALL, None)?;
        let fmt = cap.GetMixFormat()?;
        let r = (|| {
            cap.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                200_000,
                0,
                fmt,
                None,
            )?;
            cap.SetEventHandle(evento)?;
            let lector: IAudioCaptureClient = cap.GetService()?;
            let bloque = usize::from((*fmt).nBlockAlign);
            let tasa = (*fmt).nSamplesPerSec;
            let etiqueta = (*fmt).wFormatTag;
            // WAVEFORMATEXTENSIBLE: el tipo real está en SubFormat (Data1 en el byte 24).
            let sub = (etiqueta == FORMATO_EXTENSIBLE && (*fmt).cbSize >= 22)
                .then(|| std::ptr::read_unaligned((fmt as *const u8).add(24).cast::<u32>()));
            let muestra = tipo_muestra(etiqueta, (*fmt).wBitsPerSample, sub);
            let mut sal = abrir_salida(en, fmt)?;
            let tope = fotogramas_en(COLA_MAX_MS, tasa);
            stats.tasa = tasa;
            let canales = (*fmt).nChannels;
            *bloquear(&c.audio_estado) = format!("audio: {tasa} Hz, {canales} channels");
            cap.Start()?;
            let mut revision = Instant::now();
            loop {
                if c.parado() || bloquear(&c.audio_id).as_deref() != Some(id) {
                    break;
                }
                if WaitForSingleObject(evento, 100) != WAIT_OBJECT_0 {
                    continue;
                }
                loop {
                    if lector.GetNextPacketSize()? == 0 {
                        break;
                    }
                    let mut datos: *mut u8 = std::ptr::null_mut();
                    let mut n = 0u32;
                    let mut flags = 0u32;
                    lector.GetBuffer(&mut datos, &mut n, &mut flags, None, None)?;
                    let silencio = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0
                        || c.silencio.load(Ordering::Relaxed);
                    let escrito = (|| -> windows::core::Result<bool> {
                        let en_cola = sal.cliente.GetCurrentPadding()?;
                        if !cabe(en_cola, n, tope.min(sal.capacidad)) {
                            return Ok(false);
                        }
                        let p = sal.render.GetBuffer(n)?;
                        if silencio {
                            sal.render
                                .ReleaseBuffer(n, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)?;
                        } else {
                            std::ptr::copy_nonoverlapping(datos, p, n as usize * bloque);
                            let g = ganancia(c.volumen.load(Ordering::Relaxed));
                            if g < 1.0 {
                                escalar(
                                    std::slice::from_raw_parts_mut(p, n as usize * bloque),
                                    muestra,
                                    g,
                                );
                            }
                            oir_juego(std::slice::from_raw_parts(p, n as usize * bloque), muestra);
                            sal.render.ReleaseBuffer(n, 0)?;
                        }
                        Ok(true)
                    })();
                    lector.ReleaseBuffer(n)?;
                    match escrito {
                        Ok(true) => stats.copiados += u64::from(n),
                        Ok(false) => stats.descartados += u64::from(n),
                        Err(e) if e.code() == AUDCLNT_E_DEVICE_INVALIDATED => {
                            // La salida desapareció (audífonos desconectados): reabrir la nueva.
                            sal = abrir_salida(en, fmt)?;
                        }
                        Err(e) => return Err(e),
                    }
                }
                if revision.elapsed() >= Duration::from_secs(1) {
                    revision = Instant::now();
                    if id_salida_predeterminada(en).is_some_and(|nueva| nueva != sal.id) {
                        let _ = sal.cliente.Stop();
                        sal = abrir_salida(en, fmt)?;
                    }
                }
            }
            let _ = cap.Stop();
            let _ = sal.cliente.Stop();
            Ok(())
        })();
        CoTaskMemFree(Some(fmt as *const _));
        r.map(|()| stats)
    }
}

/// Hilo de audio: espera a que el hilo de video encuentre la entrada y la pasa a la salida.
pub fn hilo(c: Arc<Compartido>) {
    // SAFETY: inicio/fin de COM emparejados; el evento se cierra al salir.
    unsafe {
        let _ = AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut 0);
        let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let r = (|| -> windows::core::Result<()> {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let evento = CreateEventW(None, false, false, None)?;
            let mut ultimo_error = String::new();
            while !c.parado() {
                let id = bloquear(&c.audio_id).clone();
                let Some(id) = id else {
                    *bloquear(&c.audio_estado) = "audio: no input from the capture card".into();
                    std::thread::sleep(Duration::from_millis(300));
                    continue;
                };
                match pasar(&en, &id, &c, evento) {
                    Ok(p) => {
                        if p.descartados > 0 {
                            crate::registrar(&format!(
                                "capture: audio: dropped {} ms to avoid building up delay ({} s elapsed)",
                                p.descartados * 1000 / u64::from(p.tasa.max(1)),
                                p.copiados / u64::from(p.tasa.max(1))
                            ));
                        }
                    }
                    Err(e) => {
                        let msg = e.message();
                        if msg != ultimo_error {
                            crate::registrar(&format!("capture: audio: {msg}"));
                            ultimo_error = msg.clone();
                        }
                        *bloquear(&c.audio_estado) = format!("audio: {msg}");
                        std::thread::sleep(Duration::from_secs(1));
                    }
                }
            }
            let _ = CloseHandle(evento);
            Ok(())
        })();
        if let Err(e) = r {
            *bloquear(&c.audio_estado) = format!("audio: {}", e.message());
        }
        if com {
            CoUninitialize();
        }
    }
}

/// `WAVE_FORMAT_EXTENSIBLE`.
const FORMATO_EXTENSIBLE: u16 = 0xFFFE;

/// Paso del volumen (← → en el menú, + y − en el teclado).
pub const PASO_VOLUMEN: u32 = 10;

/// Sube o baja el volumen un paso, entre 0 y 100 %.
pub fn cambiar_volumen(v: u32, mas: bool) -> u32 {
    if mas {
        (v + PASO_VOLUMEN).min(100)
    } else {
        v.saturating_sub(PASO_VOLUMEN)
    }
}

/// Volumen (0–100 %) → factor de amplitud. Curva cuadrática: cada paso se oye parecido.
pub fn ganancia(v: u32) -> f32 {
    let x = v.min(100) as f32 / 100.0;
    x * x
}

/// Tipo de muestra del formato compartido de WASAPI (casi siempre float de 32 bits).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Muestra {
    F32,
    I16,
    /// Otro formato: el volumen no se toca (se oye al 100 %).
    Otra,
}

/// `etiqueta` = wFormatTag; `sub` = Data1 de SubFormat si es EXTENSIBLE.
pub fn tipo_muestra(etiqueta: u16, bits: u16, sub: Option<u32>) -> Muestra {
    let real = if etiqueta == FORMATO_EXTENSIBLE {
        sub.unwrap_or(0)
    } else {
        u32::from(etiqueta)
    };
    match (real, bits) {
        (3, 32) => Muestra::F32,
        (1, 16) => Muestra::I16,
        _ => Muestra::Otra,
    }
}

/// Extra: lo que suena por la salida, para que los momentos automáticos descarten lo que el
/// micrófono oye de los parlantes. Solo el volumen, y nada si están apagados.
fn oir_juego(buf: &[u8], m: Muestra) {
    use chiaki_plus::reacciones::oir_juego_f32;
    match m {
        Muestra::F32 => oir_juego_f32(buf.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c))),
        Muestra::I16 => oir_juego_f32(
            buf.as_chunks::<2>()
                .0
                .iter()
                .map(|c| f32::from(i16::from_le_bytes(*c)) / 32768.0),
        ),
        Muestra::Otra => {}
    }
}

/// Aplica la ganancia a un búfer de audio intercalado.
pub fn escalar(buf: &mut [u8], m: Muestra, g: f32) {
    match m {
        Muestra::F32 => {
            for c in buf.as_chunks_mut::<4>().0 {
                *c = (f32::from_le_bytes(*c) * g).to_le_bytes();
            }
        }
        Muestra::I16 => {
            for c in buf.as_chunks_mut::<2>().0 {
                *c = ((f32::from(i16::from_le_bytes(*c)) * g).round() as i16).to_le_bytes();
            }
        }
        Muestra::Otra => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volumen_por_pasos_y_curva() {
        assert_eq!(cambiar_volumen(100, true), 100);
        assert_eq!(cambiar_volumen(100, false), 90);
        assert_eq!(cambiar_volumen(5, false), 0);
        assert_eq!(ganancia(100), 1.0);
        assert_eq!(ganancia(0), 0.0);
        assert!((ganancia(50) - 0.25).abs() < 1e-6);
    }

    #[test]
    fn reconoce_el_formato_y_escala() {
        assert_eq!(tipo_muestra(3, 32, None), Muestra::F32);
        assert_eq!(tipo_muestra(0xFFFE, 32, Some(3)), Muestra::F32);
        assert_eq!(
            tipo_muestra(0xFFFE, 32, Some(1)),
            Muestra::Otra,
            "PCM de 32 bits"
        );
        assert_eq!(tipo_muestra(1, 16, None), Muestra::I16);
        assert_eq!(tipo_muestra(0xFFFE, 16, Some(1)), Muestra::I16);
        let mut f: Vec<u8> = [0.5f32, -1.0]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        escalar(&mut f, Muestra::F32, 0.5);
        assert_eq!(f32::from_le_bytes(f[..4].try_into().unwrap()), 0.25);
        assert_eq!(f32::from_le_bytes(f[4..].try_into().unwrap()), -0.5);
        let mut i: Vec<u8> = [1000i16, -32768]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        escalar(&mut i, Muestra::I16, 0.5);
        assert_eq!(i16::from_le_bytes([i[0], i[1]]), 500);
        assert_eq!(i16::from_le_bytes([i[2], i[3]]), -16384);
        let mut o = vec![1u8, 2, 3];
        escalar(&mut o, Muestra::Otra, 0.1);
        assert_eq!(o, vec![1, 2, 3]);
    }

    #[test]
    fn cola_de_audio_acotada() {
        let tope = fotogramas_en(COLA_MAX_MS, 48_000);
        assert_eq!(tope, 1920);
        assert!(cabe(0, 480, tope));
        assert!(cabe(1440, 480, tope));
        assert!(!cabe(1500, 480, tope));
        assert!(!cabe(u32::MAX, 1, tope));
    }
}
