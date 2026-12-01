// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Hilo de video: abre la capturadora con Media Foundation (modo de baja latencia), pide el mejor
//! modo (1080p60 YUY2 en un MS2130) y deja cada fotograma en `Compartido` para la ventana.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use windows::Win32::Media::MediaFoundation::{
    IMF2DBuffer, IMFAttributes, IMFMediaSource, IMFMediaType, IMFSample, IMFSourceReader,
    MF_LOW_LATENCY, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_FIRST_VIDEO_STREAM,
    MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED, MF_SOURCE_READERF_ENDOFSTREAM,
    MF_SOURCE_READERF_ERROR, MF_VERSION, MFCreateAttributes, MFCreateMediaType,
    MFCreateSourceReaderFromMediaSource, MFMediaType_Video, MFSTARTUP_NOSOCKET, MFShutdown,
    MFStartup, MFVideoFormat_MJPG, MFVideoFormat_NV12, MFVideoFormat_P010, MFVideoFormat_Y210,
    MFVideoFormat_YUY2, MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_2084, MFVideoTransFunc_HLG,
    MFVideoTransFunc_Unknown,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Threading::AvSetMmThreadCharacteristicsW;
use windows::core::{GUID, Interface, w};

use chiaki_i18n::t;

use super::dispositivo::{self, Camara};
use super::formato::{self, Modo, Sub};
use super::hdr::Curva;
use super::{Compartido, EstadoVideo, Fotograma, bloquear};

const FLUJO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

/// Corre `f` con COM (MTA) y Media Foundation iniciados en este hilo.
pub fn con_media_foundation<T>(
    f: impl FnOnce() -> windows::core::Result<T>,
) -> windows::core::Result<T> {
    // SAFETY: inicio/fin emparejados en el mismo hilo.
    unsafe {
        let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let r = MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET).and_then(|()| {
            let r = f();
            let _ = MFShutdown();
            r
        });
        if com {
            CoUninitialize();
        }
        r
    }
}

fn sub_de(g: GUID) -> Sub {
    match g {
        x if x == MFVideoFormat_YUY2 => Sub::Yuy2,
        x if x == MFVideoFormat_NV12 => Sub::Nv12,
        x if x == MFVideoFormat_MJPG => Sub::Mjpg,
        x if x == MFVideoFormat_P010 => Sub::P010,
        x if x == MFVideoFormat_Y210 => Sub::Y210,
        _ => Sub::Otro,
    }
}

/// Extra: la curva que dice la capturadora (`None` si no dice nada).
fn curva_de(t: &IMFMediaType) -> Option<Curva> {
    // SAFETY: lectura de un atributo de un tipo válido.
    let f = unsafe { t.GetUINT32(&MF_MT_TRANSFER_FUNCTION) }.ok()? as i32;
    match f {
        x if x == MFVideoTransFunc_2084.0 => Some(Curva::Pq),
        x if x == MFVideoTransFunc_HLG.0 => Some(Curva::Hlg),
        x if x == MFVideoTransFunc_Unknown.0 => None,
        _ => Some(Curva::Sdr),
    }
}

fn partes(v: u64) -> (u32, u32) {
    ((v >> 32) as u32, v as u32)
}

fn modo_de(t: &IMFMediaType, indice: u32) -> Option<Modo> {
    // SAFETY: lectura de atributos de un tipo válido.
    unsafe {
        let (ancho, alto) = partes(t.GetUINT64(&MF_MT_FRAME_SIZE).ok()?);
        let (fps_num, fps_den) = t.GetUINT64(&MF_MT_FRAME_RATE).map(partes).unwrap_or((0, 1));
        Some(Modo {
            indice,
            sub: sub_de(t.GetGUID(&MF_MT_SUBTYPE).ok()?),
            ancho,
            alto,
            fps_num,
            fps_den,
        })
    }
}

/// Modos nativos de la capturadora.
pub fn modos(lector: &IMFSourceReader) -> Vec<(Modo, IMFMediaType)> {
    let mut v = Vec::new();
    for i in 0.. {
        // SAFETY: índice creciente hasta MF_E_NO_MORE_TYPES.
        let Ok(t) = (unsafe { lector.GetNativeMediaType(FLUJO, i) }) else {
            break;
        };
        if let Some(m) = modo_de(&t, i) {
            v.push((m, t));
        }
    }
    v
}

pub fn abrir_lector(cam: &Camara) -> windows::core::Result<IMFSourceReader> {
    // SAFETY: activación y creación de objetos COM de Media Foundation.
    unsafe {
        let fuente: IMFMediaSource = cam.activar.ActivateObject()?;
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 1)?;
        let attrs = attrs.ok_or_else(windows::core::Error::empty)?;
        // Sin colas internas: cada ReadSample entrega el fotograma más reciente.
        attrs.SetUINT32(&MF_LOW_LATENCY, 1)?;
        let lector = MFCreateSourceReaderFromMediaSource(&fuente, &attrs)?;
        lector.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        lector.SetStreamSelection(FLUJO, true)?;
        Ok(lector)
    }
}

/// Configura el modo elegido. MJPG se pide decodificado a YUY2 (Media Foundation carga el
/// decodificador). Devuelve el modo efectivo que llegará en cada muestra y (extra) la curva que
/// dice la capturadora. Con `diez` (HDR de 10 bits), P010/Y210 antes que los de 8 bits.
pub fn configurar(
    lector: &IMFSourceReader,
    diez: bool,
) -> windows::core::Result<(Modo, Option<Curva>)> {
    let lista = modos(lector);
    let solo: Vec<Modo> = lista.iter().map(|(m, _)| *m).collect();
    // Extra: con un monitor 1440p o 4K se aprovecha una capturadora que dé más que 1080p.
    let elegido = formato::elegir_con(&solo, pixeles_monitor_mayor(), diez)
        .ok_or_else(|| error(t!("capture.video.sin_modos")))?;
    let (_, nativo) = lista
        .iter()
        .find(|(m, _)| m.indice == elegido.indice)
        .ok_or_else(windows::core::Error::empty)?;
    // SAFETY: tipos de medio válidos.
    unsafe {
        lector.SetCurrentMediaType(FLUJO, None, nativo)?;
        if elegido.sub == Sub::Mjpg {
            let salida = MFCreateMediaType()?;
            salida.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            salida.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_YUY2)?;
            salida.SetUINT64(&MF_MT_FRAME_SIZE, nativo.GetUINT64(&MF_MT_FRAME_SIZE)?)?;
            if let Ok(r) = nativo.GetUINT64(&MF_MT_FRAME_RATE) {
                salida.SetUINT64(&MF_MT_FRAME_RATE, r)?;
            }
            lector.SetCurrentMediaType(FLUJO, None, &salida)?;
        }
        let actual = lector.GetCurrentMediaType(FLUJO)?;
        let mut m = modo_de(&actual, elegido.indice).unwrap_or(elegido);
        if m.sub == Sub::Otro {
            m.sub = Sub::Yuy2;
        }
        Ok((m, curva_de(&actual).or_else(|| curva_de(nativo))))
    }
}

/// Copia la muestra a `destino` con filas sin relleno.
fn copiar(muestra: &IMFSample, modo: &Modo, destino: &mut Fotograma) -> windows::core::Result<()> {
    // Extra: P010 como NV12 y Y210 como YUY2, con 2 bytes por muestra.
    let fila = modo.sub.bytes_fila(modo.ancho as usize);
    let filas = modo.sub.filas(modo.alto as usize);
    destino.datos.resize(fila * filas, 0);
    // SAFETY: el búfer queda bloqueado mientras se lee y cada fila leída está dentro de lo que
    // Media Foundation garantiza (pitch × filas, o el largo contiguo comprobado).
    unsafe {
        let buf = muestra.GetBufferByIndex(0)?;
        if let Ok(b2) = buf.cast::<IMF2DBuffer>() {
            let mut p: *mut u8 = std::ptr::null_mut();
            let mut pitch = 0i32;
            b2.Lock2D(&mut p, &mut pitch)?;
            let paso = pitch.unsigned_abs() as usize;
            if pitch > 0 && paso >= fila {
                for (i, d) in destino.datos.chunks_exact_mut(fila).enumerate() {
                    d.copy_from_slice(std::slice::from_raw_parts(p.add(i * paso), fila));
                }
            }
            b2.Unlock2D()?;
        } else {
            let mut p: *mut u8 = std::ptr::null_mut();
            let mut largo = 0u32;
            buf.Lock(&mut p, None, Some(&mut largo))?;
            let n = destino.datos.len().min(largo as usize);
            destino.datos[..n].copy_from_slice(std::slice::from_raw_parts(p, n));
            buf.Unlock()?;
        }
    }
    destino.sub = modo.sub;
    destino.ancho = modo.ancho;
    destino.alto = modo.alto;
    destino.negro = formato::casi_negro(
        &destino.datos,
        modo.sub,
        modo.ancho as usize,
        modo.alto as usize,
        fila,
    );
    Ok(())
}

fn error(msg: &str) -> windows::core::Error {
    windows::core::Error::new(windows::core::HRESULT(0x80004005u32 as i32), msg)
}

/// Lee fotogramas hasta que se pida parar o la capturadora falle.
fn capturar(cam: &Camara, c: &Compartido) -> windows::core::Result<()> {
    c.poner_estado(EstadoVideo::Abriendo(cam.nombre.clone()));
    let lector = abrir_lector(cam)?;
    let diez = c.diez_bits.load(Ordering::Relaxed);
    let (mut modo, mut senal) = configurar(&lector, diez)?;
    crate::registrar(&format!(
        "capture: {} at {}{}",
        cam.nombre,
        modo.describir(),
        senal.map_or(String::new(), |s| format!(", signal {}", s.nombre()))
    ));
    c.poner_estado(EstadoVideo::Capturando {
        nombre: cam.nombre.clone(),
        modo,
    });
    *bloquear(&c.audio_id) = buscar_audio(cam);
    let mut reserva = Fotograma::vacio();
    while !c.parado() {
        // Extra: cambió «HDR de 10 bits»: se vuelve a abrir con el modo que toque.
        if c.diez_bits.load(Ordering::Relaxed) != diez {
            crate::registrar("capture: 10-bit preference changed, reopening");
            return Ok(());
        }
        let mut flags = 0u32;
        let mut muestra: Option<IMFSample> = None;
        // SAFETY: lectura síncrona; los punteros apuntan a variables locales.
        unsafe { lector.ReadSample(FLUJO, 0, None, Some(&mut flags), None, Some(&mut muestra))? };
        if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
            return Err(error(t!("capture.video.no_responde")));
        }
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            return Err(error(t!("capture.video.cerro")));
        }
        if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
            // SAFETY: tipo actual del flujo seleccionado.
            if let Ok(t) = unsafe { lector.GetCurrentMediaType(FLUJO) }
                && let Some(m) = modo_de(&t, modo.indice)
            {
                modo = Modo {
                    sub: if m.sub == Sub::Otro { modo.sub } else { m.sub },
                    ..m
                };
                senal = curva_de(&t);
                c.poner_estado(EstadoVideo::Capturando {
                    nombre: cam.nombre.clone(),
                    modo,
                });
            }
        }
        let Some(muestra) = muestra else { continue };
        copiar(&muestra, &modo, &mut reserva)?;
        reserva.llegada = Instant::now();
        reserva.senal = senal;
        {
            let mut f = bloquear(&c.fotograma);
            reserva.secuencia = f.secuencia + 1;
            std::mem::swap(&mut *f, &mut reserva);
        }
        c.capturados.fetch_add(1, Ordering::Relaxed);
        c.nuevo.senalar();
    }
    Ok(())
}

/// Entrada de audio del mismo aparato que el video.
pub fn buscar_audio(cam: &Camara) -> Option<String> {
    let contenedor = dispositivo::instancia_de_enlace(&cam.enlace)
        .and_then(|i| dispositivo::contenedor_de_instancia(&i));
    let entradas = dispositivo::entradas_audio().ok()?;
    dispositivo::audio_de(&entradas, contenedor, &cam.nombre).map(|e| e.id)
}

fn esperar(c: &Compartido, d: Duration) {
    let fin = Instant::now() + d;
    while !c.parado() && Instant::now() < fin {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Hilo de video: busca la capturadora, captura y, si se desconecta, reintenta.
pub fn hilo(c: Arc<Compartido>, preferida: Option<String>) {
    // SAFETY: nombre de tarea MMCSS constante; el handle se libera al terminar el hilo.
    let _ = unsafe { AvSetMmThreadCharacteristicsW(w!("Capture"), &mut 0) };
    let r = con_media_foundation(|| {
        let mut ultimo_error = String::new();
        while !c.parado() {
            c.poner_estado(EstadoVideo::Buscando);
            match dispositivo::capturadora(preferida.as_deref()) {
                Ok(Some(cam)) => {
                    if let Err(e) = capturar(&cam, &c) {
                        let msg = e.message();
                        if msg != ultimo_error {
                            crate::registrar(&format!("capture: error: {msg}"));
                            ultimo_error = msg.clone();
                        }
                        *bloquear(&c.audio_id) = None;
                        c.poner_estado(EstadoVideo::Error(msg));
                    }
                }
                Ok(None) => c.poner_estado(EstadoVideo::SinCapturadora),
                Err(e) => c.poner_estado(EstadoVideo::Error(e.message())),
            }
            esperar(&c, Duration::from_secs(1));
        }
        Ok(())
    });
    if let Err(e) = r {
        c.poner_estado(EstadoVideo::Error(e.message()));
    }
}

/// Fuente de prueba sin capturadora: barras de color YUY2 1080p60 con una franja que se mueve.
pub fn hilo_prueba(c: Arc<Compartido>) {
    let (w, h) = (1920u32, 1080u32);
    let modo = Modo {
        indice: 0,
        sub: Sub::Yuy2,
        ancho: w,
        alto: h,
        fps_num: 60,
        fps_den: 1,
    };
    c.poner_estado(EstadoVideo::Capturando {
        nombre: "fuente de prueba".into(),
        modo,
    });
    // Barras BT.709 limitado: blanco, amarillo, cian, verde, magenta, rojo, azul, negro.
    let barras: [(u8, u8, u8); 8] = [
        (235, 128, 128),
        (219, 16, 138),
        (188, 154, 16),
        (173, 42, 26),
        (78, 214, 230),
        (63, 102, 240),
        (32, 240, 118),
        (16, 128, 128),
    ];
    let periodo = Duration::from_micros(16_667);
    let inicio = Instant::now();
    let mut reserva = Fotograma::vacio();
    let mut n = 0u64;
    while !c.parado() {
        let fila = w as usize * 2;
        reserva.datos.resize(fila * h as usize, 0);
        let franja = (n * 8 % u64::from(w)) as usize;
        for (y, f) in reserva.datos.chunks_exact_mut(fila).enumerate() {
            for (par, p) in f.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let x = par * 2;
                let (yy, cb, cr) = if y > 900 && x.abs_diff(franja) < 24 {
                    (235, 128, 128)
                } else {
                    barras[x * 8 / w as usize]
                };
                *p = [yy, cb, yy, cr];
            }
        }
        reserva.sub = Sub::Yuy2;
        reserva.ancho = w;
        reserva.alto = h;
        reserva.negro = false;
        reserva.llegada = Instant::now();
        {
            let mut f = bloquear(&c.fotograma);
            reserva.secuencia = f.secuencia + 1;
            std::mem::swap(&mut *f, &mut reserva);
        }
        c.capturados.fetch_add(1, Ordering::Relaxed);
        c.nuevo.senalar();
        n += 1;
        let siguiente = inicio + periodo * n as u32;
        if let Some(d) = siguiente.checked_duration_since(Instant::now()) {
            std::thread::sleep(d);
        }
    }
}

/// Extra: fuente de prueba HDR (con `CHIAKI_PRUEBA_HDR`): P010 HDR10 1080p60 (ver
/// [`crate::hdr::prueba_p010`]), para ver el HDR del visor sin una capturadora que lo dé.
pub fn hilo_prueba_hdr(c: Arc<Compartido>) {
    let (w, h) = (1920u32, 1080u32);
    let modo = Modo {
        indice: 0,
        sub: Sub::P010,
        ancho: w,
        alto: h,
        fps_num: 60,
        fps_den: 1,
    };
    c.poner_estado(EstadoVideo::Capturando {
        nombre: "fuente de prueba HDR".into(),
        modo,
    });
    let imagen = crate::hdr::prueba_p010(w as usize, h as usize);
    let periodo = Duration::from_micros(16_667);
    let inicio = Instant::now();
    let mut reserva = Fotograma::vacio();
    let mut n = 0u64;
    while !c.parado() {
        reserva.datos.clone_from(&imagen);
        reserva.sub = Sub::P010;
        reserva.ancho = w;
        reserva.alto = h;
        reserva.negro = false;
        reserva.senal = Some(Curva::Pq);
        reserva.llegada = Instant::now();
        {
            let mut f = bloquear(&c.fotograma);
            reserva.secuencia = f.secuencia + 1;
            std::mem::swap(&mut *f, &mut reserva);
        }
        c.capturados.fetch_add(1, Ordering::Relaxed);
        c.nuevo.senalar();
        n += 1;
        let siguiente = inicio + periodo * n as u32;
        if let Some(d) = siguiente.checked_duration_since(Instant::now()) {
            std::thread::sleep(d);
        }
    }
}

/// Texto para `pswrap-tune captura`: capturadoras, modos y audio.
pub fn describir() -> Vec<String> {
    let r = con_media_foundation(|| {
        let mut v = Vec::new();
        let camaras = dispositivo::camaras()?;
        if camaras.is_empty() {
            v.push(format!("  [--] {}", t!("capture.diagnostico.ninguna")));
        }
        for cam in &camaras {
            let es = dispositivo::es_capturadora(&cam.nombre, &cam.enlace);
            v.push(format!(
                "  [{}] {}",
                if es { "OK" } else { "--" },
                if es {
                    t!("capture.diagnostico.capturadora", nombre = cam.nombre)
                } else {
                    t!("capture.diagnostico.no_capturadora", nombre = cam.nombre)
                }
            ));
            if !es {
                continue;
            }
            match abrir_lector(cam) {
                Ok(lector) => {
                    let lista = modos(&lector);
                    let solo: Vec<Modo> = lista.iter().map(|(m, _)| *m).collect();
                    let mut vistos: Vec<String> = solo.iter().map(Modo::describir).collect();
                    vistos.dedup();
                    v.push(format!(
                        "       {}",
                        t!("capture.diagnostico.modos", lista = vistos.join(", "))
                    ));
                    if let Some(m) = formato::elegir_para(&solo, pixeles_monitor_mayor()) {
                        v.push(format!(
                            "       {}",
                            t!("capture.diagnostico.se_usa", modo = m.describir())
                        ));
                        if let Some(c) = formato::consejo(&m) {
                            v.push(format!("  [!!] {c}"));
                        }
                    }
                }
                Err(e) => v.push(format!(
                    "       {}",
                    t!("capture.diagnostico.no_abre", error = e.message())
                )),
            }
            match buscar_audio(cam) {
                Some(id) => {
                    let nombre = dispositivo::entradas_audio()
                        .ok()
                        .and_then(|l| l.into_iter().find(|e| e.id == id))
                        .map(|e| e.nombre)
                        .unwrap_or(id);
                    v.push(format!(
                        "       {}",
                        t!("capture.diagnostico.audio", nombre = nombre)
                    ));
                }
                None => v.push(format!("       {}", t!("capture.diagnostico.sin_audio"))),
            }
        }
        Ok(v)
    });
    r.unwrap_or_else(|e| vec![format!("  [!!] Media Foundation: {}", e.message())])
}

/// Extra: píxeles del monitor más grande conectado (físicos: el proceso es «per monitor v2»).
fn pixeles_monitor_mayor() -> u64 {
    use windows::Win32::Foundation::{LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
    use windows::core::BOOL;
    unsafe extern "system" fn uno(_: HMONITOR, _: HDC, r: *mut RECT, dato: LPARAM) -> BOOL {
        // SAFETY: `r` lo da Windows y `dato` apunta al u64 de abajo durante la enumeración.
        unsafe {
            let r = &*r;
            let px = (r.right - r.left).max(0) as u64 * (r.bottom - r.top).max(0) as u64;
            let mayor = &mut *(dato.0 as *mut u64);
            *mayor = (*mayor).max(px);
        }
        BOOL(1)
    }
    let mut mayor = 0u64;
    // SAFETY: la función de arriba solo escribe en `mayor`, que vive durante la llamada.
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(uno),
            LPARAM(&mut mayor as *mut u64 as isize),
        );
    }
    mayor
}
