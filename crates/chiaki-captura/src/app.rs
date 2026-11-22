//! Ventana del visor: pantalla completa sin bordes, atajos de teclado, avisos y estadísticas.

use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use serde_json::{Value as Json, json};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, ValidateRect,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{
    ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
};
use windows::Win32::System::Threading::{
    ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, SetPriorityClass,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VIRTUAL_KEY, VK_CONTROL, VK_ESCAPE, VK_F1, VK_F2, VK_F3, VK_F9, VK_F11, VK_M,
    VK_Q, VK_RETURN, VK_SHIFT, VK_W,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW,
    DestroyWindow, DispatchMessageW, GWL_STYLE, HTCLIENT, HWND_TOP, IDC_ARROW, IDI_APPLICATION,
    LoadCursorW, LoadIconW, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE,
    PeekMessageW, PostQuitMessage, QS_ALLINPUT, RegisterClassExW, SIZE_MINIMIZED, SW_SHOW,
    SWP_FRAMECHANGED, SWP_NOOWNERZORDER, SetCursor, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    TranslateMessage, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_MOUSEMOVE, WM_PAINT,
    WM_QUIT, WM_SETCURSOR, WM_SIZE, WM_SYSKEYDOWN, WNDCLASSEXW, WS_EX_APPWINDOW,
    WS_OVERLAPPEDWINDOW, WS_POPUP, WS_VISIBLE,
};
use windows::core::{PCWSTR, w};

use super::formato::{self, COLORES};
use super::pantalla::{Aviso, Pantalla};
use super::{Compartido, EstadoVideo, audio, bloquear, video};
use chiaki_plus::grabacion::{self, Grabacion};
use chiaki_plus::presencia::Presencia;

/// Clase y título casan con `chiaki_plus::obs::ESCENA_CAPTURADORA` (OBS captura esta ventana).
const CLASE: PCWSTR = w!("ChiakiCaptura");
const TITULO: &str = "PS5 por capturadora";
const AYUDA: &str =
    "F9 clip · F11 pantalla completa · F2 colores · F3 modo limpio · M silenciar · Ctrl+Q salir";
/// Sin fotogramas durante este tiempo = sin señal HDMI.
const SIN_SENAL: Duration = Duration::from_millis(1500);
/// Negro continuo durante este tiempo = probablemente HDCP activo en la PS5.
const NEGRO_HDCP: Duration = Duration::from_secs(6);
/// Cuánto se muestra el consejo de USB 3 al empezar a capturar en un modo pobre.
const CONSEJO_USB: Duration = Duration::from_secs(10);

pub struct Opciones {
    /// Fuente sintética en vez de la capturadora (para probar sin el aparato).
    pub prueba: bool,
    /// Cerrar solo tras N segundos.
    pub segundos: Option<u64>,
    /// Empezar en ventana aunque la última vez fuera a pantalla completa.
    pub ventana: bool,
    /// Parte del nombre de la capturadora si hay varias.
    pub dispositivo: Option<String>,
    /// Con `prueba`: abrir igual OBS y los clips (para probar la cadena completa).
    pub con_obs: bool,
}

pub struct Informe {
    pub mostrados: u64,
    pub capturados: u64,
    pub segundos: f64,
    /// Media de llegada del fotograma → presentación.
    pub latencia_ms: f64,
    pub modo: Option<String>,
}

impl Informe {
    pub fn resumen(&self) -> String {
        let fps = |n: u64| {
            if self.segundos > 0.0 {
                n as f64 / self.segundos
            } else {
                0.0
            }
        };
        format!(
            "{}{:.1} fps capturados, {:.1} fps mostrados, {:.1} ms de la captura a la pantalla, {:.0} s",
            self.modo
                .as_deref()
                .map(|m| format!("{m}: "))
                .unwrap_or_default(),
            fps(self.capturados),
            fps(self.mostrados),
            self.latencia_ms,
            self.segundos
        )
    }
}

#[derive(Clone, Copy, Debug)]
enum Evento {
    Tecla {
        vk: VIRTUAL_KEY,
        ctrl: bool,
        shift: bool,
        alt: bool,
    },
    Tamano,
    Repintar,
}

thread_local! {
    static EVENTOS: RefCell<Vec<Evento>> = const { RefCell::new(Vec::new()) };
    static ULTIMO_MOUSE: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// El cursor se esconde tras 2 s sin mover el mouse (se juega con el control y así no sale en
/// grabaciones ni en lo que compartes); vuelve al moverlo.
const CURSOR_QUIETO: Duration = Duration::from_secs(2);

fn cursor_oculto() -> bool {
    ULTIMO_MOUSE
        .get()
        .is_none_or(|t| t.elapsed() >= CURSOR_QUIETO)
}

fn empujar(e: Evento) {
    EVENTOS.with(|v| v.borrow_mut().push(e));
}

extern "system" fn proc_ventana(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: llamadas de Win32 con la ventana que nos pasa el sistema.
    unsafe {
        match msg {
            WM_SIZE => {
                if wp.0 as u32 != SIZE_MINIMIZED {
                    empujar(Evento::Tamano);
                }
                LRESULT(0)
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let vk = VIRTUAL_KEY(wp.0 as u16);
                let alt = (lp.0 >> 29) & 1 == 1;
                let ctrl = GetKeyState(i32::from(VK_CONTROL.0)) < 0;
                let shift = GetKeyState(i32::from(VK_SHIFT.0)) < 0;
                // Alt+F4 lo resuelve Windows (cierra la ventana).
                if msg == WM_SYSKEYDOWN && vk.0 == 0x73 {
                    return DefWindowProcW(hwnd, msg, wp, lp);
                }
                empujar(Evento::Tecla {
                    vk,
                    ctrl,
                    shift,
                    alt,
                });
                LRESULT(0)
            }
            WM_SETCURSOR if (lp.0 & 0xFFFF) as u32 == HTCLIENT && cursor_oculto() => {
                SetCursor(None);
                LRESULT(1)
            }
            WM_MOUSEMOVE => {
                let estaba_oculto = cursor_oculto();
                ULTIMO_MOUSE.set(Some(Instant::now()));
                if estaba_oculto {
                    SetCursor(LoadCursorW(None, IDC_ARROW).ok());
                }
                LRESULT(0)
            }
            WM_PAINT => {
                let _ = ValidateRect(Some(hwnd), None);
                empujar(Evento::Repintar);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

struct Config {
    color: usize,
    pantalla_completa: bool,
    silencio: bool,
    /// Modo limpio (F3): sin avisos temporales, para grabar o compartir en Discord.
    limpio: bool,
    /// Veces abierto: la ayuda de teclas solo sale las primeras.
    aperturas: u64,
}

const APERTURAS_CON_AYUDA: u64 = 3;

fn cargar_config() -> Config {
    let j: Json = std::fs::read_to_string(super::ruta_config())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Json::Null);
    Config {
        color: j
            .get("color")
            .and_then(Json::as_u64)
            .map_or(0, |c| c as usize % COLORES.len()),
        pantalla_completa: j
            .get("pantalla_completa")
            .and_then(Json::as_bool)
            .unwrap_or(true),
        silencio: j.get("silencio").and_then(Json::as_bool).unwrap_or(false),
        limpio: j.get("limpio").and_then(Json::as_bool).unwrap_or(false),
        aperturas: j.get("aperturas").and_then(Json::as_u64).unwrap_or(0),
    }
}

fn guardar_config(c: &Config) {
    let j = json!({
        "color": c.color,
        "pantalla_completa": c.pantalla_completa,
        "silencio": c.silencio,
        "limpio": c.limpio,
        "aperturas": c.aperturas,
    });
    let _ = std::fs::write(super::ruta_config(), j.to_string());
}

fn crear_ventana() -> windows::core::Result<HWND> {
    // SAFETY: registro de clase y creación de ventana estándar.
    unsafe {
        let instancia = GetModuleHandleW(None)?;
        let clase = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(proc_ventana),
            hInstance: instancia.into(),
            hIcon: LoadIconW(None, IDI_APPLICATION)?,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASE,
            ..Default::default()
        };
        RegisterClassExW(&clase);
        let mut r = RECT {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        };
        AdjustWindowRectEx(&mut r, WS_OVERLAPPEDWINDOW, false, WS_EX_APPWINDOW)?;
        let titulo: Vec<u16> = TITULO.encode_utf16().chain([0]).collect();
        CreateWindowExW(
            WS_EX_APPWINDOW,
            CLASE,
            PCWSTR(titulo.as_ptr()),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            r.right - r.left,
            r.bottom - r.top,
            None,
            None,
            Some(instancia.into()),
            None,
        )
    }
}

/// Pasa la ventana a pantalla completa sin bordes (cubre el monitor: Windows la presenta en
/// «Independent Flip», igual que un juego a pantalla completa) o la devuelve a ventana.
fn pantalla_completa(hwnd: HWND, si: bool, guardada: &mut Option<RECT>) {
    // SAFETY: ventana propia; estructuras inicializadas con su tamaño.
    unsafe {
        if si {
            let mut r = RECT::default();
            let _ = windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut r);
            *guardada = Some(r);
            let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(mon, &mut info).as_bool() {
                return;
            }
            let m = info.rcMonitor;
            SetWindowLongPtrW(hwnd, GWL_STYLE, (WS_POPUP | WS_VISIBLE).0 as isize);
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOP),
                m.left,
                m.top,
                m.right - m.left,
                m.bottom - m.top,
                SWP_FRAMECHANGED | SWP_NOOWNERZORDER,
            );
        } else {
            SetWindowLongPtrW(
                hwnd,
                GWL_STYLE,
                (WS_OVERLAPPEDWINDOW | WS_VISIBLE).0 as isize,
            );
            let r = guardada.unwrap_or(RECT {
                left: 100,
                top: 100,
                right: 1380,
                bottom: 820,
            });
            let _ = SetWindowPos(
                hwnd,
                None,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_FRAMECHANGED | SWP_NOOWNERZORDER,
            );
        }
    }
}

/// Esconde el cursor ya si está quieto sobre la ventana (sin esperar a que se mueva).
fn esconder_cursor_si_toca(hwnd: HWND) {
    let mut p = windows::Win32::Foundation::POINT::default();
    // SAFETY: consultas de cursor/ventana sin efectos secundarios salvo SetCursor.
    unsafe {
        if windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p).is_ok()
            && windows::Win32::UI::WindowsAndMessaging::WindowFromPoint(p) == hwnd
        {
            SetCursor(None);
        }
    }
}

/// Qué aviso mostrar según el estado de la captura.
fn aviso_de_estado(
    estado: &EstadoVideo,
    ultimo: Option<Instant>,
    desde_captura: Instant,
    negro_desde: Option<Instant>,
    ahora: Instant,
) -> Option<Aviso> {
    let centro = |t: String| {
        Some(Aviso {
            texto: t,
            centrado: true,
        })
    };
    match estado {
        EstadoVideo::Buscando => centro("Buscando la capturadora…".into()),
        EstadoVideo::SinCapturadora => centro(
            "No encuentro la capturadora\nConéctala a un USB 3.0 de la placa (atrás, azul o rojo)"
                .into(),
        ),
        EstadoVideo::Abriendo(n) => centro(format!("Abriendo «{n}»…")),
        EstadoVideo::Error(e) => centro(format!("La capturadora falló: {e}\nReintentando…")),
        EstadoVideo::Capturando { modo, .. } => {
            let referencia = ultimo.unwrap_or(desde_captura).max(desde_captura);
            if ahora.duration_since(referencia) >= SIN_SENAL {
                centro(
                    "Sin señal de la PS5\nEnciéndela con el botón PS del control y revisa el cable HDMI"
                        .into(),
                )
            } else if negro_desde.is_some_and(|t| ahora.duration_since(t) >= NEGRO_HDCP) {
                Some(Aviso {
                    texto: "¿Todo negro? En la PS5: Ajustes → Sistema → HDMI → desactiva «Habilitar HDCP»"
                        .into(),
                    centrado: false,
                })
            } else if ahora.duration_since(desde_captura) < CONSEJO_USB {
                formato::consejo(modo).map(|t| Aviso {
                    texto: t.into(),
                    centrado: false,
                })
            } else {
                None
            }
        }
    }
}

/// Abre el visor y corre hasta que se cierre la ventana.
pub fn correr(op: Opciones) -> Result<Informe, String> {
    let error = |e: windows::core::Error| e.message();
    // SAFETY: llamadas de proceso sin requisitos especiales.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS);
        // Se juega con el control (sin teclado ni mouse): que Windows no apague la pantalla ni
        // suspenda el PC a mitad de partida.
        SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED);
    }
    let mut cfg = cargar_config();
    let c = Arc::new(Compartido::nuevo().map_err(error)?);
    c.silencio.store(cfg.silencio, Ordering::Relaxed);

    let hwnd = crear_ventana().map_err(error)?;
    let mut pantalla = Pantalla::nueva(hwnd).map_err(error)?;
    let mut guardada = None;
    // SAFETY: ventana recién creada.
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
    }
    let mut completa = cfg.pantalla_completa && !op.ventana;
    if completa {
        pantalla_completa(hwnd, true, &mut guardada);
    }

    let hilos = {
        let cv = Arc::clone(&c);
        let ca = Arc::clone(&c);
        let pref = op.dispositivo.clone();
        let v = if op.prueba {
            std::thread::spawn(move || video::hilo_prueba(cv))
        } else {
            std::thread::spawn(move || video::hilo(cv, pref))
        };
        let a = std::thread::spawn(move || audio::hilo(ca));
        (v, a)
    };

    let inicio = Instant::now();
    let mut temporal: Option<(Aviso, Instant)> = None;
    if !cfg.limpio && cfg.aperturas < APERTURAS_CON_AYUDA {
        temporal = Some((
            Aviso {
                texto: AYUDA.into(),
                centrado: false,
            },
            inicio + Duration::from_secs(5),
        ));
    }
    cfg.aperturas += 1;
    guardar_config(&cfg);
    let mut cursor_escondido = false;

    // Grabación de la partida + clips (F9) + versión TikTok: lo mismo que en Remote Play,
    // con su escena de OBS («07 PS5 capturadora (chiaki)», captura esta ventana).
    let ajustes = chiaki_settings::Settings::open(None).ok();
    let grabar: Option<&'static Grabacion> = (!op.prueba || op.con_obs).then(|| {
        let config = ajustes
            .as_ref()
            .map(grabacion::config_de)
            .unwrap_or_default();
        // Vive lo que el proceso (los momentos automáticos la usan desde su hilo).
        let g: &'static Grabacion = Box::leak(Box::new(Grabacion::con_escena(
            chiaki_plus::obs::ESCENA_CAPTURADORA,
        )));
        g.sesion_iniciada(config);
        g
    });
    let reacciones = grabar
        .zip(ajustes.as_ref())
        .and_then(|(g, s)| grabacion::reacciones_de(s, g));
    // Discord: la consola se busca en la red para saber a qué juegas.
    let presencia = ajustes
        .as_ref()
        .filter(|s| s.plus_discord() && !op.prueba)
        .map(|s| Presencia::nueva(s.plus_discord_app_id()));
    if let Some(p) = &presencia {
        p.sesion_iniciada(None, true, "Capturadora HDMI".into());
    }
    drop(ajustes);
    let mut ultimo_seq = 0u64;
    let mut ultimo_fotograma: Option<Instant> = None;
    let mut negro_desde: Option<Instant> = None;
    let mut desde_captura = inicio;
    let mut estado_previo = EstadoVideo::Buscando;
    let mut aviso_previo: Option<Aviso> = None;
    let mut mostrados = 0u64;
    let mut suma_latencia = Duration::ZERO;
    let mut modo_txt: Option<String> = None;
    let mut salir = false;

    while !salir {
        // SAFETY: espera de mensajes/evento con handles válidos.
        unsafe {
            MsgWaitForMultipleObjectsEx(Some(&[c.nuevo.0]), 50, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    salir = true;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if salir {
            break;
        }
        let ahora = Instant::now();
        let mut repintar = false;
        let eventos: Vec<Evento> = EVENTOS.with(|v| std::mem::take(&mut *v.borrow_mut()));
        for e in eventos {
            match e {
                Evento::Tamano => {
                    pantalla.redimensionar().map_err(error)?;
                    repintar = true;
                }
                Evento::Repintar => repintar = true,
                // Ctrl+Shift+… son los atajos de OBS (grabar, clips): no son para el visor.
                Evento::Tecla {
                    ctrl: true,
                    shift: true,
                    ..
                } => {}
                Evento::Tecla { vk, ctrl, alt, .. } => {
                    let mut toast = None;
                    if vk == VK_F9 {
                        match grabar {
                            Some(g) => g.guardar_clip(),
                            None => toast = Some("Clips desactivados en la prueba".to_owned()),
                        }
                    } else if vk == VK_F11 || (alt && vk == VK_RETURN) {
                        completa = !completa;
                        pantalla_completa(hwnd, completa, &mut guardada);
                        cfg.pantalla_completa = completa;
                        guardar_config(&cfg);
                    } else if vk == VK_ESCAPE && completa {
                        completa = false;
                        pantalla_completa(hwnd, false, &mut guardada);
                        cfg.pantalla_completa = false;
                        guardar_config(&cfg);
                    } else if vk == VK_F2 {
                        cfg.color = (cfg.color + 1) % COLORES.len();
                        guardar_config(&cfg);
                        let (m, r) = COLORES[cfg.color];
                        toast = Some(format!(
                            "Colores: {} (F2 para cambiar)",
                            formato::nombre_color(m, r)
                        ));
                    } else if vk == VK_M {
                        cfg.silencio = !cfg.silencio;
                        c.silencio.store(cfg.silencio, Ordering::Relaxed);
                        guardar_config(&cfg);
                        toast = Some(if cfg.silencio {
                            "Audio silenciado (M)".into()
                        } else {
                            "Audio activado (M)".into()
                        });
                    } else if vk == VK_F1 {
                        toast = Some(AYUDA.into());
                    } else if vk == VK_F3 {
                        cfg.limpio = !cfg.limpio;
                        guardar_config(&cfg);
                        // Este aviso sale siempre (también al activar el modo limpio).
                        temporal = Some((
                            Aviso {
                                texto: if cfg.limpio {
                                    "Modo limpio: sin avisos en pantalla (F3 para quitarlo)".into()
                                } else {
                                    "Avisos en pantalla activados (F3)".into()
                                },
                                centrado: false,
                            },
                            ahora + Duration::from_millis(1500),
                        ));
                    } else if ctrl && (vk == VK_Q || vk == VK_W) {
                        // SAFETY: ventana propia.
                        let _ = unsafe { DestroyWindow(hwnd) };
                    }
                    if let Some(t) = toast.filter(|_| !cfg.limpio) {
                        temporal = Some((
                            Aviso {
                                texto: t,
                                centrado: false,
                            },
                            ahora + Duration::from_millis(2500),
                        ));
                    }
                    repintar = true;
                }
            }
        }
        if op
            .segundos
            .is_some_and(|s| ahora.duration_since(inicio) >= Duration::from_secs(s))
        {
            // SAFETY: ventana propia.
            let _ = unsafe { DestroyWindow(hwnd) };
        }

        // Fotograma nuevo → a la GPU.
        let mut llegada = None;
        {
            let f = bloquear(&c.fotograma);
            if f.secuencia != ultimo_seq {
                ultimo_seq = f.secuencia;
                pantalla.gpu.subir(&f).map_err(error)?;
                llegada = Some(f.llegada);
                ultimo_fotograma = Some(f.llegada);
                negro_desde = if f.negro {
                    negro_desde.or(Some(ahora))
                } else {
                    None
                };
            }
        }
        let estado = bloquear(&c.estado).clone();
        if estado != estado_previo {
            if let EstadoVideo::Capturando { modo, nombre } = &estado {
                desde_captura = ahora;
                modo_txt = Some(format!("{nombre}, {}", modo.describir()));
            }
            estado_previo = estado.clone();
        }
        for a in grabar.map(Grabacion::avisos).unwrap_or_default() {
            if !cfg.limpio || a.error {
                temporal = Some((
                    Aviso {
                        texto: a.texto,
                        centrado: false,
                    },
                    ahora + Duration::from_secs(if a.error { 5 } else { 3 }),
                ));
            }
        }
        if temporal.as_ref().is_some_and(|(_, hasta)| ahora >= *hasta) {
            temporal = None;
        }
        let aviso = aviso_de_estado(&estado, ultimo_fotograma, desde_captura, negro_desde, ahora)
            .filter(|a| a.centrado)
            .or_else(|| temporal.as_ref().map(|(a, _)| a.clone()))
            .or_else(|| {
                aviso_de_estado(&estado, ultimo_fotograma, desde_captura, negro_desde, ahora)
                    .filter(|_| !cfg.limpio)
            });
        let ocultar = cursor_oculto();
        if ocultar && !cursor_escondido {
            esconder_cursor_si_toca(hwnd);
        }
        cursor_escondido = ocultar;
        if aviso != aviso_previo {
            aviso_previo = aviso.clone();
            repintar = true;
        }

        if llegada.is_some() || repintar {
            pantalla.esperar_turno(20);
            let (m, r) = COLORES[cfg.color];
            pantalla
                .presentar(formato::yuv_a_rgb(m, r), aviso.as_ref())
                .map_err(error)?;
            if let Some(t) = llegada {
                mostrados += 1;
                suma_latencia += t.elapsed();
            }
        }
    }

    c.parar.store(true, Ordering::Relaxed);
    c.nuevo.senalar();
    // SAFETY: devuelve a Windows el control del apagado de pantalla.
    unsafe {
        SetThreadExecutionState(ES_CONTINUOUS);
    }
    if let Some(p) = &presencia {
        p.sesion_terminada();
    }
    drop(reacciones);
    if let Some(g) = grabar {
        g.sesion_terminada();
        // Para la grabación/búfer que abrimos y cierra OBS si lo abrimos nosotros.
        g.salir(Duration::from_secs(6));
    }
    // El hilo de video puede estar bloqueado en ReadSample sin señal: no se le espera.
    drop(hilos);
    let segundos = inicio.elapsed().as_secs_f64();
    Ok(Informe {
        mostrados,
        capturados: c.capturados.load(Ordering::Relaxed),
        segundos,
        latencia_ms: if mostrados > 0 {
            suma_latencia.as_secs_f64() * 1000.0 / mostrados as f64
        } else {
            0.0
        },
        modo: modo_txt,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formato::{Modo, Sub};

    #[test]
    fn avisos_segun_la_senal() {
        let t0 = Instant::now();
        let capt = EstadoVideo::Capturando {
            nombre: "x".into(),
            modo: Modo {
                indice: 0,
                sub: Sub::Yuy2,
                ancho: 1920,
                alto: 1080,
                fps_num: 60,
                fps_den: 1,
            },
        };
        let s = |ms: u64| t0 + Duration::from_millis(ms);
        // Recién abierta, sin fotogramas todavía: sin aviso hasta 1.5 s.
        assert_eq!(aviso_de_estado(&capt, None, t0, None, s(500)), None);
        let a = aviso_de_estado(&capt, None, t0, None, s(1600)).unwrap();
        assert!(a.centrado && a.texto.contains("Sin señal"));
        // Llegan fotogramas: sin aviso.
        assert_eq!(
            aviso_de_estado(&capt, Some(s(1590)), t0, None, s(1600)),
            None
        );
        // Negro sostenido: pista de HDCP abajo.
        let a = aviso_de_estado(&capt, Some(s(9000)), t0, Some(s(2000)), s(9000)).unwrap();
        assert!(!a.centrado && a.texto.contains("HDCP"));
        // En USB 2 (MJPG): consejo abajo durante los primeros segundos.
        let mjpg = EstadoVideo::Capturando {
            nombre: "x".into(),
            modo: Modo {
                indice: 0,
                sub: Sub::Mjpg,
                ancho: 1920,
                alto: 1080,
                fps_num: 60,
                fps_den: 1,
            },
        };
        let a = aviso_de_estado(&mjpg, Some(s(1000)), t0, None, s(1000)).unwrap();
        assert!(!a.centrado && a.texto.contains("USB 3"));
        assert_eq!(
            aviso_de_estado(&mjpg, Some(s(11000)), t0, None, s(11000)),
            None
        );
        assert!(
            aviso_de_estado(&EstadoVideo::SinCapturadora, None, t0, None, t0)
                .unwrap()
                .texto
                .contains("USB 3.0")
        );
    }
}
