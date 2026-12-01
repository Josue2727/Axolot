// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Puente con `chiaki-plus`: grabación continua con OBS, clips (F9), versión TikTok y
//! Discord Rich Presence. Los hilos viven en `chiaki-plus`; aquí solo se les avisa del
//! inicio/fin del stream y se recogen sus avisos como toasts.

use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use chiaki_i18n::t;
use chiaki_plus::grabacion::{self, Grabacion};
use chiaki_plus::presencia::{self, Presencia};

use crate::backend::sessions::{video_profile_for, ConnectRequest, StreamTelemetry};
use crate::backend::Backend;
use crate::components::{ToastData, ToastKind};

static GRABACION: OnceLock<Grabacion> = OnceLock::new();
static PRESENCIA: OnceLock<Presencia> = OnceLock::new();
static ACTIVA: AtomicBool = AtomicBool::new(false);
static REACCIONES: std::sync::Mutex<Option<chiaki_plus::reacciones::Reacciones>> =
    std::sync::Mutex::new(None);
static CONECTAR: OnceLock<String> = OnceLock::new();
/// Extra: control local por HTTP mientras hay stream (Ajustes → Extras → Control local).
static CONTROL: Mutex<Option<chiaki_plus::control::Servidor>> = Mutex::new(None);
/// Extra: qué se está jugando («PS5 · Remote Play · 1080p60 · 15 Mbps»), para el informe de
/// rendimiento.
static MODO: Mutex<String> = Mutex::new(String::new());

/// Extra: la primera vez (sin las claves guardadas) enciende RTX Video si la GPU en uso lo tiene:
/// superresolución y HDR (el HDR solo actúa en un monitor con el HDR de Windows), o la
/// superresolución de Intel con una Intel. Después manda lo que elija el usuario.
///
/// El resumen de la GPU se calcula siempre aquí, en el hilo principal y antes de crear la
/// ventana (unas décimas de segundo, una vez por arranque), para no crear dispositivos D3D11 en
/// paralelo con gpui. Luego queda en caché para Ajustes y las sesiones.
pub fn ajustes_gpu_recomendados(s: &mut chiaki_settings::Settings) {
    let r = chiaki_nvidia::resumen::resumen();
    let falta_vsr = !s.has_key("settings/nv_rtx_vsr");
    let falta_hdr = !s.has_key("settings/nv_rtx_hdr");
    let falta_intel = !s.has_key("settings/intel_vsr");
    if !falta_vsr && !falta_hdr && !falta_intel {
        return;
    }
    if falta_vsr {
        s.set_nv_rtx_vsr_enabled(r.rtx_vsr());
    }
    if falta_hdr {
        s.set_nv_rtx_hdr_enabled(r.rtx_hdr());
    }
    if falta_intel {
        s.set_intel_vsr_enabled(r.intel_vsr());
    }
    tracing::info!(
        "plus: recommended GPU settings: RTX Video super resolution {}, HDR {}; Intel super resolution {}",
        s.nv_rtx_vsr_enabled(),
        s.nv_rtx_hdr_enabled(),
        s.intel_vsr_enabled()
    );
    if let Err(e) = s.save() {
        tracing::warn!("plus: could not save the GPU settings: {e}");
    }
}

/// Extra: la primera vez (sin las claves guardadas), los ajustes de stream que le convienen a
/// este PC: resolución, fps y códec según su decodificador, su pantalla y su red, la
/// superresolución AMD con una Radeon… (ver `chiaki_equipo`). Solo rellena lo que el usuario
/// nunca guardó; el botón «Ajustar para este PC» de Ajustes › Stream lo aplica todo.
///
/// Como `ajustes_gpu_recomendados`: en el hilo principal y antes de crear la ventana. Con
/// todas las claves guardadas ni se mira el PC.
pub fn ajustes_del_equipo(s: &mut chiaki_settings::Settings) {
    if !chiaki_equipo::faltan(s) {
        return;
    }
    let (r, cambios) = ajustar_al_equipo(s, false);
    tracing::info!("plus: stream settings for this PC: {r:?}; changed: {cambios:?}");
    if let Err(e) = s.save() {
        tracing::warn!("plus: could not save the stream settings for this PC: {e}");
    }
}

/// Mira el PC y escribe lo que le conviene (`todas`: también lo ya guardado). No guarda el
/// archivo.
pub fn ajustar_al_equipo(
    s: &mut chiaki_settings::Settings,
    todas: bool,
) -> (chiaki_equipo::Recomendacion, Vec<chiaki_equipo::Cambio>) {
    let mut e = chiaki_equipo::detectar();
    e.whisper_gpu = chiaki_plus::subtitulos::disponible().is_some_and(|w| w.en_gpu());
    let r = chiaki_equipo::recomendar(&e, &chiaki_equipo::Actual::de(s));
    let cambios = chiaki_equipo::aplicar(s, &r, todas);
    (r, cambios)
}

fn resolucion_txt(r: chiaki_settings::settings::ResolutionPreset) -> &'static str {
    use chiaki_settings::settings::ResolutionPreset;
    match r {
        ResolutionPreset::P360 => "360p",
        ResolutionPreset::P540 => "540p",
        ResolutionPreset::P720 => "720p",
        ResolutionPreset::P1080 => "1080p",
    }
}

/// «1080p · 60 fps · H.265»: lo principal del video (bienvenida y avisos).
pub fn resumen_video(
    res: chiaki_settings::settings::ResolutionPreset,
    fps: chiaki_settings::settings::FpsPreset,
    codec: chiaki_settings::settings::Codec,
) -> String {
    use chiaki_settings::settings::Codec;
    let codec = match codec {
        Codec::H264 => "H.264",
        Codec::H265 => "H.265",
        Codec::H265Hdr => "H.265 HDR",
    };
    format!("{} · {} fps · {codec}", resolucion_txt(res), fps as i32)
}

/// El aviso de «Ajustar para este PC»: qué quedó (título) y, si la resolución no llegó a
/// 1080p, por qué (mensaje).
pub fn aviso_del_equipo(
    r: &chiaki_equipo::Recomendacion,
    cambio: bool,
) -> (String, Option<String>) {
    use chiaki_equipo::Limite;
    let mut partes = vec![resumen_video(r.resolucion_local, r.fps, r.codec_local)];
    if r.amd_sr {
        partes.push("AMD VideoSR".to_owned());
    }
    if r.rtx_vsr {
        partes.push("RTX Video".to_owned());
    }
    if r.subtitulos == Some(false) {
        partes.push(t!("settings.stream.auto_no_subtitles").to_owned());
    }
    let detail = partes.join(" · ");
    let titulo = if cambio {
        t!("settings.stream.auto_done", detail = detail)
    } else {
        t!("settings.stream.auto_same", detail = detail)
    };
    let res = resolucion_txt(r.resolucion_local);
    let motivo = match r.limite {
        Limite::Ninguno => None,
        Limite::Pantalla { ancho, alto } => Some(t!(
            "settings.stream.auto_limit_display",
            res = res,
            w = ancho,
            h = alto
        )),
        Limite::WiFi { mbps } => Some(t!(
            "settings.stream.auto_limit_wifi",
            res = res,
            mbps = mbps
        )),
        Limite::Memoria { mib } => Some(t!(
            "settings.stream.auto_limit_memory",
            res = res,
            gb = mib.div_ceil(1024)
        )),
        Limite::Procesador { .. } => Some(t!("settings.stream.auto_limit_cpu", res = res)),
        Limite::Grafica => Some(t!("settings.stream.auto_limit_gpu", res = res)),
    };
    (titulo, motivo)
}

/// `axolot --conectar <consola>`: al abrir, ir directo al stream de esa consola (acceso
/// directo «Jugar PS5»). Vale el apodo registrado (PS5-123) o una IP.
pub fn conectar_al_abrir(consola: String) {
    let _ = CONECTAR.set(consola);
}

/// Consola pedida con `--conectar`, ya resuelta.
pub fn consola_al_abrir(settings: &chiaki_settings::Settings) -> Option<crate::backend::HostId> {
    resolver(CONECTAR.get()?, settings)
}

fn resolver(pedida: &str, settings: &chiaki_settings::Settings) -> Option<crate::backend::HostId> {
    let pedida = pedida.trim();
    let por_nombre = settings
        .registered_hosts()
        .into_iter()
        .find(|h| h.server_nickname.eq_ignore_ascii_case(pedida))
        .or_else(|| {
            // Sin nombre exacto y una sola consola registrada: esa.
            let todas = settings.registered_hosts();
            (todas.len() == 1 && pedida.parse::<IpAddr>().is_err()).then(|| todas[0])
        });
    match por_nombre {
        Some(h) => Some(crate::backend::HostId::Registered {
            mac: *h.server_mac.mac(),
        }),
        None if pedida.parse::<IpAddr>().is_ok() => Some(crate::backend::HostId::Address {
            host: pedida.to_owned(),
        }),
        None => {
            tracing::warn!("plus: --conectar '{pedida}': no registered console with that name");
            None
        }
    }
}

/// «Remote Play · 1080p60 · 100 Mbps».
pub fn modo(alto: u32, fps: u32, kbps: u32, remoto: bool) -> String {
    let via = if remoto {
        "Remote Play por internet"
    } else {
        "Remote Play"
    };
    format!("{via} · {alto}p{fps} · {} Mbps", kbps.div_ceil(1000))
}

/// El stream ya muestra video. `request = None` en el stream de prueba.
pub fn al_conectar(backend: &Backend, request: Option<&ConnectRequest>) {
    if ACTIVA.swap(true, Ordering::SeqCst) {
        return;
    }
    let s = backend.settings().lock().unwrap_or_else(|e| e.into_inner());
    aplicar_nitidez(&s);
    let config = grabacion::config_de(&s);
    let g: &'static Grabacion = GRABACION.get_or_init(Grabacion::nueva);
    g.sesion_iniciada(config);
    control_al_dia(&s);
    // Extra: los clips sin juego llevan el nombre de la consola (una PS4 no sale como «PS5»).
    if let Some(req) = request {
        chiaki_plus::clips::poner_consola(if req.ps5 { "PS5" } else { "PS4" });
    }
    *MODO.lock().unwrap_or_else(|e| e.into_inner()) = match request {
        Some(req) => {
            let p = video_profile_for(req, &s);
            let remoto = matches!(req.link, crate::backend::sessions::LinkQuality::Remote);
            format!(
                "{} · {}",
                if req.ps5 { "PS5" } else { "PS4" },
                modo(p.height, p.max_fps, p.bitrate, remoto)
            )
        }
        None => "Remote Play".to_owned(),
    };
    // Extra: las extensiones con código se enteran (sin nada secreto del pedido).
    crate::extensiones::sesion_iniciada(&s, request);
    *REACCIONES.lock().unwrap_or_else(|e| e.into_inner()) = grabacion::reacciones_de(&s, g);
    if !s.plus_discord() {
        return;
    }
    let Some(req) = request else {
        return;
    };
    let Ok(ip) = req.host.parse::<IpAddr>() else {
        // PSN (sin IP local): la consola no responde al descubrimiento.
        return;
    };
    let p = video_profile_for(req, &s);
    let remoto = matches!(req.link, crate::backend::sessions::LinkQuality::Remote);
    let texto = modo(p.height, p.max_fps, p.bitrate, remoto);
    let app_id = s.plus_discord_app_id();
    let juego = presencia::juego_fijo_de(&s.plus_discord_juego());
    drop(s);
    PRESENCIA
        .get_or_init(|| Presencia::nueva(app_id, juego))
        .sesion_iniciada(Some(ip), req.ps5, texto);
}

/// Fuerza de la nitidez estilo FSR según los ajustes (`plus/upscaler` = `off` la apaga).
pub fn fuerza_nitidez(s: &chiaki_settings::Settings) -> f32 {
    match s.plus_upscaler().trim().to_ascii_lowercase().as_str() {
        "off" | "no" | "apagado" | "ninguno" => 0.0,
        _ => s.plus_nitidez().clamp(0.0, 1.0) as f32,
    }
}

/// Texto de la opción «Automático» del idioma: en Windows nombra a Windows; en Linux, al sistema.
pub fn idioma_automatico() -> &'static str {
    if cfg!(windows) {
        chiaki_i18n::t!("language.auto")
    } else {
        chiaki_i18n::t!("language.auto_system")
    }
}

/// Lleva la nitidez al render (vale en caliente, también desde Ajustes).
pub fn aplicar_nitidez(s: &chiaki_settings::Settings) {
    let f = fuerza_nitidez(s);
    // En Windows los aplica el sink de D3D11; en Linux, el sombreador de superficies de gpui
    // (mismos valores: ver chiaki_render::presenter::color_actual).
    {
        chiaki_render::gpu_sink::sys::set_nitidez(f);
        chiaki_render::gpu_sink::sys::set_tearing(s.plus_tearing());
        chiaki_render::gpu_sink::sys::set_viveza(s.plus_viveza() as f32);
        // Extra: brillo, contraste y gamma (Ajustes → Extras → Imagen).
        chiaki_render::gpu_sink::sys::set_ajuste(
            s.plus_brillo() as f32,
            s.plus_contraste() as f32,
            s.plus_gamma() as f32,
        );
        // Extra: saturación, temperatura, FXAA y la LUT .cube (Ajustes → Extras → Imagen).
        chiaki_render::gpu_sink::sys::set_grado(
            s.plus_saturacion() as f32,
            s.plus_temperatura() as f32,
            s.plus_fxaa(),
        );
        chiaki_render::gpu_sink::sys::set_lut(lut_cargada(&s.plus_lut()), s.plus_lut_fuerza() as f32);
    }
    chiaki_input::atajos::set_activos(s.plus_atajos_mando());
    chiaki_input::sdl::set_enderezar(s.plus_enderezar());
    // Extra: vibración de Xbox/8BitDo y otros (encendida/apagada y fuerza).
    chiaki_input::rumble::set_vibracion_otros(
        s.plus_vibracion_otros(),
        s.plus_vibracion_fuerza().clamp(0, 200) as u8,
    );
    tracing::info!(
        "plus: video sharpness {f:.2} · vibrance {:.2} · no vsync wait: {}",
        s.plus_viveza(),
        s.plus_tearing()
    );
}

/// Extra: la LUT .cube de Ajustes, leída una sola vez por ruta (los deslizadores llaman a
/// [`aplicar_nitidez`] a cada paso). `""` o una que no se puede leer = sin LUT.
pub fn lut_cargada(ruta: &str) -> Option<Arc<chiaki_media::lut::Cubo>> {
    type Guardada = Option<(String, Option<Arc<chiaki_media::lut::Cubo>>)>;
    static GUARDADA: Mutex<Guardada> = Mutex::new(None);
    let mut g = GUARDADA.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((r, cubo)) = g.as_ref() {
        if r == ruta {
            return cubo.clone();
        }
    }
    let cubo = if ruta.is_empty() {
        None
    } else {
        match chiaki_media::lut::abrir(std::path::Path::new(ruta)) {
            Ok(c) => Some(Arc::new(c)),
            Err(e) => {
                tracing::warn!("plus: could not read the color LUT: {e}");
                None
            }
        }
    };
    *g = Some((ruta.to_owned(), cubo.clone()));
    cubo
}

/// Telemetría de la sesión en curso y cuándo empezó (para el resumen de calidad).
static CALIDAD: Mutex<Option<(Arc<StreamTelemetry>, std::time::Instant)>> = Mutex::new(None);
/// Avisos propios de este puente (además de los de la grabación).
static AVISOS: Mutex<Vec<ToastData>> = Mutex::new(Vec::new());

/// La vista del stream ya tiene la telemetría: empieza a contar la sesión.
pub fn seguir_calidad(t: &Arc<StreamTelemetry>) {
    let mut c = CALIDAD.lock().unwrap_or_else(|e| e.into_inner());
    if c.as_ref().is_none_or(|(v, _)| !Arc::ptr_eq(v, t)) {
        *c = Some((Arc::clone(t), std::time::Instant::now()));
    }
}

/// Resumen de calidad de la sesión que termina (toast + `data\calidad.jsonl`).
fn resumir_calidad() {
    let Some((t, desde)) = CALIDAD.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return;
    };
    let c = chiaki_plus::calidad::Contadores {
        bytes: t.video_bytes.load(Ordering::Relaxed),
        frames: t.video_frames.load(Ordering::Relaxed),
        perdidos: t.video_frames_lost.load(Ordering::Relaxed),
        cortes_audio: t.audio_underflows.load(Ordering::Relaxed),
    };
    let Some(r) = chiaki_plus::calidad::resumir(c, desde.elapsed()) else {
        return;
    };
    tracing::info!("plus: quality: {} ({c:?})", r.texto());
    chiaki_plus::calidad::guardar(&r);
    let mut texto = r.texto();
    if let Some(consejo) = r.consejo() {
        texto = format!("{texto}. {consejo}");
    }
    let mut toast = ToastData::new(
        if r.con_problemas() {
            ToastKind::Warn
        } else {
            ToastKind::Success
        },
        texto,
    );
    toast.timeout = Duration::from_secs(if r.con_problemas() { 10 } else { 6 });
    AVISOS.lock().unwrap_or_else(|e| e.into_inner()).push(toast);
}

/// El stream terminó (Quit, X o vuelta al inicio). Idempotente.
pub fn al_terminar() {
    resumir_calidad();
    if !ACTIVA.swap(false, Ordering::SeqCst) {
        return;
    }
    CONTROL.lock().unwrap_or_else(|e| e.into_inner()).take();
    // Extra: si se estaba midiendo, el informe se guarda con lo que haya.
    parar_informe();
    REACCIONES.lock().unwrap_or_else(|e| e.into_inner()).take();
    crate::extensiones::sesion_terminada();
    if let Some(g) = GRABACION.get() {
        g.sesion_terminada();
    }
    if let Some(p) = PRESENCIA.get() {
        p.sesion_terminada();
    }
}

/// Cierre de la app: deja OBS como estaba antes de que lo tocáramos.
pub fn al_salir() {
    al_terminar();
    if let Some(g) = GRABACION.get() {
        g.salir(Duration::from_secs(6));
    }
}

/// Aviso informativo suelto (toast) desde cualquier parte de la app.
pub fn avisar(texto: &str) {
    avisar_como(ToastKind::Info, texto, 6);
}

/// Aviso suelto (toast) de otro tipo y con su duración, desde cualquier hilo.
pub fn avisar_como(tipo: ToastKind, texto: &str, segundos: u64) {
    let mut t = ToastData::new(tipo, texto.to_owned());
    t.timeout = Duration::from_secs(segundos);
    AVISOS.lock().unwrap_or_else(|e| e.into_inner()).push(t);
}

/// Extra: arranca, cambia o para el control local por HTTP (al conectar y al tocar Ajustes;
/// al terminar el stream se para). Solo escucha con un stream en marcha.
pub fn control_al_dia(s: &chiaki_settings::Settings) {
    use chiaki_plus::control::{Config, Servidor};
    let config = ACTIVA
        .load(Ordering::SeqCst)
        .then(|| Config::de(s.plus_control(), s.plus_control_puerto(), &s.plus_control_token()))
        .flatten();
    let mut c = CONTROL.lock().unwrap_or_else(|e| e.into_inner());
    if c.as_ref().map(Servidor::config) == config.as_ref() {
        return;
    }
    *c = None;
    if let Some(config) = config {
        *c = Servidor::iniciar(config, manejar_control)
            .inspect_err(|e| tracing::warn!("plus: could not start the local control: {e}"))
            .ok();
    }
}

/// Órdenes del control local durante Remote Play (PS5, PS4 o Xbox).
fn manejar_control(orden: chiaki_plus::control::Orden) -> chiaki_plus::control::Respuesta {
    use chiaki_plus::control::{Cambio, Estado, Orden, Respuesta};
    let g = GRABACION.get();
    match orden {
        Orden::Estado => Respuesta::Estado(Estado {
            origen: "remote_play",
            grabando: g.and_then(Grabacion::grabando),
            // Remote Play no hace capturas propias: las hace la consola (Crear).
            capturas: false,
            clips: g.is_some(),
            midiendo: chiaki_media::medicion::activa(),
        }),
        Orden::Captura => Respuesta::NoDisponible("screenshots_unavailable"),
        Orden::Grabar(cambio) => {
            let Some(g) = g else {
                return Respuesta::NoDisponible("recording_unavailable");
            };
            match (cambio, g.grabando()) {
                (Cambio::Alternar, _)
                | (Cambio::Empezar, Some(false))
                | (Cambio::Parar, Some(true)) => g.alternar_grabacion(),
                (Cambio::Empezar, Some(true)) | (Cambio::Parar, Some(false)) => {}
                (_, None) => return Respuesta::NoDisponible("recording_state_unknown"),
            }
            Respuesta::Hecho
        }
        Orden::Clip(segundos) => match g {
            Some(g) => {
                g.guardar_clip_de(segundos.unwrap_or(grabacion::CLIP_POR_DEFECTO));
                Respuesta::Hecho
            }
            None => Respuesta::NoDisponible("clips_unavailable"),
        },
        Orden::Informe(minutos) => {
            empezar_informe(minutos);
            Respuesta::Hecho
        }
        Orden::InformeParar => {
            parar_informe();
            Respuesta::Hecho
        }
        Orden::Marca => {
            marca_informe();
            Respuesta::Hecho
        }
    }
}

/// Extra: empieza el informe de rendimiento de `minutos` (menú rápido o control local).
pub fn empezar_informe(minutos: u32) -> bool {
    let origen = MODO.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let empezado = chiaki_media::medicion::empezar(
        Duration::from_secs(u64::from(minutos) * 60),
        if origen.is_empty() {
            "Remote Play".to_owned()
        } else {
            origen
        },
    );
    if empezado {
        avisar_como(ToastKind::Info, &t!("informe.empezado", n = minutos), 5);
    }
    empezado
}

/// Extra: para el informe de rendimiento (si se medía) y lo guarda.
pub fn parar_informe() {
    if let Some(m) = chiaki_media::medicion::parar() {
        guardar_informe(m);
    }
}

/// Extra: F10: una marca en el informe de rendimiento.
pub fn marca_informe() {
    let texto = match chiaki_media::medicion::marca() {
        Some((n, t)) => t!(
            "informe.marca_puesta",
            n = n,
            t = chiaki_media::medicion::reloj(t)
        ),
        None => t!("informe.marca_sin").to_owned(),
    };
    avisar_como(ToastKind::Info, &texto, 3);
}

/// Extra: guarda el informe en otro hilo y avisa cuando está.
fn guardar_informe(m: chiaki_media::medicion::Medicion) {
    std::thread::spawn(move || {
        match chiaki_plus::informe::guardar(&m, &chiaki_plus::informe::carpeta()) {
            Ok(ruta) => {
                let nombre = ruta
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                avisar_como(
                    ToastKind::Success,
                    &t!("informe.guardado", name = nombre),
                    8,
                );
            }
            Err(e) => {
                tracing::warn!("plus: could not save the performance report: {e}");
                avisar_como(ToastKind::Warn, t!("informe.guardado_error"), 8);
            }
        }
    });
}

/// F9 durante el stream.
pub fn guardar_clip() {
    GRABACION.get_or_init(Grabacion::nueva).guardar_clip();
}

/// Panel del stream: empezar o parar la grabación de la partida.
pub fn alternar_grabacion() {
    GRABACION.get_or_init(Grabacion::nueva).alternar_grabacion();
}

/// Panel del stream: empezar o parar el directo (la plataforma se pone en OBS).
pub fn alternar_directo() {
    GRABACION.get_or_init(Grabacion::nueva).alternar_directo();
}

/// Directo en marcha («En directo · 12:34», «Reconectando…»); `None` si no hay.
pub fn directo() -> Option<String> {
    GRABACION
        .get()
        .and_then(Grabacion::directo)
        .map(|d| d.texto())
}

/// ¿OBS graba? `None` si aún no se sabe (o no hay grabación en esta sesión).
pub fn grabando() -> Option<bool> {
    GRABACION.get().and_then(Grabacion::grabando)
}

/// «Streamer mode» (el de chiaki, compartido con la capturadora): oculta IPs, MAC, PIN y
/// cuentas en la app para poder compartirla en Discord. Devuelve el valor nuevo.
pub fn alternar_streamer(s: &mut chiaki_settings::Settings) -> bool {
    let v = !s.streamer_mode();
    s.set_streamer_mode(v);
    if let Err(e) = s.save() {
        tracing::warn!("plus: could not save streamer mode: {e}");
    }
    let mut t = ToastData::new(
        ToastKind::Success,
        if v {
            t!("plus.streamer.on")
        } else {
            t!("plus.streamer.off")
        },
    );
    t.timeout = Duration::from_secs(5);
    AVISOS.lock().unwrap_or_else(|e| e.into_inner()).push(t);
    v
}

/// Dirección de una consola para mostrarla (oculta en modo streamer).
pub fn direccion_visible(oculta: bool, addr: &str) -> String {
    if addr.is_empty() {
        t!("plus.streamer.psn_remote").to_owned()
    } else if oculta {
        t!("plus.streamer.ip_hidden").to_owned()
    } else {
        addr.to_owned()
    }
}

/// ¿Está el modo streamer? (lectura rápida de los ajustes).
pub fn modo_streamer(backend: &Backend) -> bool {
    backend
        .settings()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .streamer_mode()
}

/// Avisos pendientes de los hilos, como toasts.
pub fn toasts() -> Vec<ToastData> {
    // Extra: el informe de rendimiento termina solo al cumplirse el tiempo (esto se llama en
    // cada cuadro de la interfaz).
    if let Some(m) = chiaki_media::medicion::terminada() {
        guardar_informe(m);
    }
    let mut v: Vec<ToastData> =
        std::mem::take(&mut *AVISOS.lock().unwrap_or_else(|e| e.into_inner()));
    let Some(g) = GRABACION.get() else {
        return v;
    };
    v.extend(g.avisos().into_iter().map(|a| {
        let mut t = ToastData::new(
            if a.error {
                ToastKind::Warn
            } else {
                ToastKind::Success
            },
            a.texto,
        );
        t.timeout = Duration::from_secs(if a.error { 6 } else { 3 });
        t
    }));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resuelve_la_consola_pedida() {
        let dir = std::env::temp_dir().join(format!("chiaki-plus-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let s = chiaki_settings::Settings::open_at(chiaki_settings::settings::SettingsPaths {
            settings: dir.join("settings.ini"),
            default_settings: dir.join("settings.ini"),
            placebo: dir.join("placebo.ini"),
            base: dir.clone(),
        })
        .unwrap();
        assert!(matches!(
            resolver(" 192.168.1.50 ", &s),
            Some(crate::backend::HostId::Address { host }) if host == "192.168.1.50"
        ));
        assert!(resolver("PS5-123", &s).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn describe_el_modo() {
        assert_eq!(
            modo(1080, 60, 100_000, false),
            "Remote Play · 1080p60 · 100 Mbps"
        );
        assert_eq!(
            modo(720, 30, 15_500, true),
            "Remote Play por internet · 720p30 · 16 Mbps"
        );
    }
}
