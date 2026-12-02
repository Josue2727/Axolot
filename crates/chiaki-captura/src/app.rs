// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Ventana del visor: pantalla completa sin bordes, atajos de teclado, avisos y estadísticas.

use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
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
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI,
    SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VIRTUAL_KEY, VK_ADD, VK_BACK, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_F1, VK_F2, VK_F3,
    VK_F4, VK_F5, VK_F6, VK_F7, VK_F8, VK_F9, VK_F10, VK_F11, VK_F12, VK_LEFT, VK_M, VK_OEM_MINUS,
    VK_OEM_PLUS, VK_Q, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_SUBTRACT, VK_TAB, VK_UP, VK_W,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW,
    DestroyWindow, DispatchMessageW, GWL_STYLE, HTCLIENT, HWND_TOP, IDC_ARROW, IDI_APPLICATION,
    LoadCursorW, LoadIconW, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE,
    PeekMessageW, PostQuitMessage, QS_ALLINPUT, RegisterClassExW, SIZE_MINIMIZED, SW_SHOW,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER, SetCursor,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage, WM_CLOSE, WM_DESTROY,
    WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE,
    WM_PAINT, WM_QUIT, WM_RBUTTONUP, WM_SETCURSOR, WM_SETFOCUS, WM_SIZE, WM_SYSKEYDOWN, WM_SYSKEYUP,
    WNDCLASSEXW, WS_EX_APPWINDOW, WS_OVERLAPPEDWINDOW, WS_POPUP, WS_VISIBLE,
};
use windows::core::{PCWSTR, w};

use super::capa::{Capa, Contenido, Encima};
use super::consola::{self, Consola, Fuente};
use super::formato::{self, COLORES};
use super::afmf;
use super::interpolar::{Fluidez, Temporizador, Toca};
use super::mando::Mando;
use super::menu::{self, Accion, EstadoMando, Menu, TeclaMenu};
use super::opciones;
use super::pantalla::{Aviso, Gpu, Pantalla};
use super::teclado::Teclado;
use super::{Compartido, EstadoVideo, audio, bloquear, foto, video};
use chiaki_i18n::t;
use chiaki_plus::grabacion::{self, Grabacion};
use chiaki_plus::presencia::Presencia;

/// Clase y título casan con `chiaki_plus::obs::ESCENA_CAPTURADORA` (OBS captura esta ventana).
const CLASE: PCWSTR = w!("ChiakiCaptura");
const TITULO: &str = "PS5 por capturadora";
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
            "{}{:.1} fps captured, {:.1} fps shown, {:.1} ms from capture to screen, {:.0} s",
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Boton {
    /// Se soltó el izquierdo (un clic).
    Izquierdo,
    Derecho,
    /// Extra: se apretó el izquierdo (en la barra del volumen empieza a arrastrar).
    Apretar,
    /// Extra: el ratón se movió con el izquierdo apretado.
    Arrastre,
}

/// Extra: botón izquierdo apretado en el `wParam` de `WM_MOUSEMOVE` (`MK_LBUTTON`).
const MK_IZQUIERDO: usize = 0x0001;

#[derive(Clone, Copy, Debug)]
enum Evento {
    Tecla {
        vk: VIRTUAL_KEY,
        ctrl: bool,
        shift: bool,
        alt: bool,
        /// Repetición de Windows por tenerla apretada (bit 30 de lParam).
        repetida: bool,
    },
    /// Ratón en coordenadas de la ventana; `None` = solo se movió.
    Raton {
        x: i32,
        y: i32,
        boton: Option<Boton>,
    },
    /// Extra: tecla soltada y ventana sin foco (para el teclado → PS5).
    TeclaSuelta {
        vk: VIRTUAL_KEY,
    },
    SinFoco,
    /// Extra: la ventana recuperó el foco del teclado (para el log).
    ConFoco,
    Tamano,
    Repintar,
}

fn raton(lp: LPARAM, boton: Option<Boton>) -> Evento {
    Evento::Raton {
        x: i32::from((lp.0 & 0xFFFF) as u16 as i16),
        y: i32::from(((lp.0 >> 16) & 0xFFFF) as u16 as i16),
        boton,
    }
}

/// Tecla con el menú abierto.
fn tecla_de_menu(vk: VIRTUAL_KEY) -> Option<TeclaMenu> {
    Some(match vk {
        VK_UP => TeclaMenu::Arriba,
        VK_DOWN => TeclaMenu::Abajo,
        VK_LEFT => TeclaMenu::Izquierda,
        VK_RIGHT => TeclaMenu::Derecha,
        VK_RETURN | VK_SPACE => TeclaMenu::Aceptar,
        VK_ESCAPE | VK_BACK => TeclaMenu::Cerrar,
        VK_TAB => TeclaMenu::Alternar,
        _ => return None,
    })
}

/// Extra: la dirección de una flecha (para mover el menú con Ctrl + flechas).
fn direccion_de_flecha(vk: VIRTUAL_KEY) -> Option<(f32, f32)> {
    Some(match vk {
        VK_LEFT => (-1.0, 0.0),
        VK_RIGHT => (1.0, 0.0),
        VK_UP => (0.0, -1.0),
        VK_DOWN => (0.0, 1.0),
        _ => return None,
    })
}

/// Atajos de teclado del visor.
fn accion_de_tecla(vk: VIRTUAL_KEY, ctrl: bool, alt: bool, completa: bool) -> Option<Accion> {
    Some(match vk {
        VK_F9 => Accion::Clip,
        VK_F12 => Accion::Captura,
        // Extra: marca en el informe de rendimiento.
        VK_F10 => Accion::Marca,
        VK_F4 => Accion::Estadisticas,
        VK_F5 => Accion::Nitidez,
        VK_F6 => Accion::Fluidez,
        VK_F7 => Accion::RtxVsr,
        VK_F8 => Accion::RtxHdr,
        VK_OEM_PLUS | VK_ADD => Accion::VolumenMas,
        VK_OEM_MINUS | VK_SUBTRACT => Accion::VolumenMenos,
        VK_F11 => Accion::PantallaCompleta,
        VK_RETURN if alt => Accion::PantallaCompleta,
        VK_ESCAPE if completa => Accion::QuitarPantallaCompleta,
        VK_F2 => Accion::Colores,
        VK_M => Accion::Sonido,
        VK_F1 => Accion::Ayuda,
        VK_F3 => Accion::Limpio,
        VK_Q | VK_W if ctrl => Accion::Salir,
        _ => return None,
    })
}

/// Extra: guarda «HDR de la capturadora» en los ajustes (lo comparte con Ajustes).
fn guardar_hdr(p: crate::hdr::Pedido) {
    std::thread::spawn(move || {
        if let Ok(mut s) = chiaki_settings::Settings::open(None) {
            s.set_plus_captura_hdr(p.clave().to_owned());
            if let Err(e) = s.save() {
                tracing::warn!("capture: could not save the HDR option: {e}");
            }
        }
    });
}

/// Guarda el modo streamer en los ajustes de chiaki (lo comparte con Remote Play).
fn guardar_streamer(v: bool) {
    std::thread::spawn(move || {
        if let Ok(mut s) = chiaki_settings::Settings::open(None) {
            s.set_streamer_mode(v);
            if let Err(e) = s.save() {
                tracing::warn!("capture: could not save streamer mode: {e}");
            }
        }
    });
}

thread_local! {
    static EVENTOS: RefCell<Vec<Evento>> = const { RefCell::new(Vec::new()) };
    static ULTIMO_MOUSE: Cell<Option<Instant>> = const { Cell::new(None) };
    /// Extra: el mouse está dentro del juego (como stick): el cursor no se muestra.
    static RATON_DENTRO: Cell<bool> = const { Cell::new(false) };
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
            // Extra: al pasar a un monitor con otra escala (p. ej. del 4K al 150 % a uno 1080p al
            // 100 %), el tamaño que propone Windows, para que la ventana mida lo mismo a la vista.
            WM_DPICHANGED => {
                let r = &*(lp.0 as *const RECT);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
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
                    repetida: (lp.0 >> 30) & 1 == 1,
                });
                LRESULT(0)
            }
            WM_KEYUP | WM_SYSKEYUP => {
                empujar(Evento::TeclaSuelta {
                    vk: VIRTUAL_KEY(wp.0 as u16),
                });
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_KILLFOCUS => {
                empujar(Evento::SinFoco);
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_SETFOCUS => {
                empujar(Evento::ConFoco);
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_SETCURSOR
                if (lp.0 & 0xFFFF) as u32 == HTCLIENT
                    && (cursor_oculto() || RATON_DENTRO.get()) =>
            {
                SetCursor(None);
                LRESULT(1)
            }
            WM_MOUSEMOVE => {
                let estaba_oculto = cursor_oculto();
                ULTIMO_MOUSE.set(Some(Instant::now()));
                if estaba_oculto && !RATON_DENTRO.get() {
                    SetCursor(LoadCursorW(None, IDC_ARROW).ok());
                }
                // Extra: con el izquierdo apretado es un arrastre (la barra del volumen).
                let arrastre = wp.0 & MK_IZQUIERDO != 0;
                empujar(raton(lp, arrastre.then_some(Boton::Arrastre)));
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                empujar(raton(lp, Some(Boton::Apretar)));
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                empujar(raton(lp, Some(Boton::Izquierdo)));
                LRESULT(0)
            }
            WM_RBUTTONUP => {
                empujar(raton(lp, Some(Boton::Derecho)));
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
    /// Volumen del audio de la consola (0–100 %).
    volumen: u32,
    /// Estadísticas privadas (F4).
    estadisticas: bool,
    /// Nivel de nitidez AMD CAS (índice de [`NITIDEZ`]).
    nitidez: u8,
    /// Fluidez AMD (F6): imágenes intermedias con AMF FRC. Apagada de entrada: suma retraso.
    fluidez: bool,
    /// Extra: AFMF del driver de AMD mientras el visor está abierto (fila del menú). Apagado
    /// de entrada: es un ajuste de toda la tarjeta.
    afmf: bool,
    /// Extra: NVIDIA RTX Video Super Resolution (F7). De entrada, encendida si la GPU la tiene.
    rtx_vsr: bool,
    /// Extra: NVIDIA RTX Video HDR (F8). De entrada, encendido si la GPU lo tiene (solo actúa en
    /// un monitor con el HDR de Windows).
    rtx_hdr: bool,
    /// Extra: AMD FSR 4 con flujo óptico (F7 sin NVIDIA). Apagado de entrada: usa GPU.
    fsr: bool,
    /// Modo limpio (F3): sin avisos temporales, para grabar o compartir en Discord.
    limpio: bool,
    /// Veces abierto: la ayuda de teclas solo sale las primeras.
    aperturas: u64,
    /// Extra: dónde quedó el menú rápido si se movió (arrastrándolo o con Ctrl + flechas).
    menu_pos: menu::Posicion,
}

const APERTURAS_CON_AYUDA: u64 = 3;

/// Niveles de nitidez AMD FidelityFX CAS (F5): clave del nombre (se traduce al mostrarlo) e
/// intensidad (`None` = apagada).
const NITIDEZ: [(&str, Option<f32>); 4] = [
    ("capture.nitidez.apagada", None),
    ("capture.nitidez.suave", Some(0.0)),
    ("capture.nitidez.media", Some(0.5)),
    ("capture.nitidez.fuerte", Some(1.0)),
];
/// Nivel con el que empieza: se nota sin exagerar.
const NITIDEZ_INICIAL: u8 = 2;

/// Nuevo nivel de nitidez tras una acción del menú o del teclado.
fn nivel_nitidez(actual: u8, accion: Accion) -> u8 {
    let ultimo = NITIDEZ.len() as u8 - 1;
    match accion {
        Accion::NitidezMas => (actual + 1).min(ultimo),
        Accion::NitidezMenos => actual.saturating_sub(1),
        // Extra: clic en uno de sus botones del menú.
        Accion::NitidezNivel(n) => n.min(ultimo),
        _ => (actual + 1) % (ultimo + 1),
    }
}

/// Extra: qué genera las imágenes intermedias de la fluidez.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ModoFluidez {
    Apagada,
    /// AMF FRC (F6, como siempre).
    Frc,
    /// AMD FSR Frame Generation 4 (IA, Radeon RX 9000; opción de Ajustes).
    Ia,
}

fn modo_fluidez(frc: bool, ia: bool) -> ModoFluidez {
    if ia {
        ModoFluidez::Ia
    } else if frc {
        ModoFluidez::Frc
    } else {
        ModoFluidez::Apagada
    }
}

/// Extra: el modo tras F6, Enter en su botón del menú (`FluidezMas`) o `FluidezMenos`: F6
/// enciende la IA si está lista (`ia_lista`: RX 9000 con las DLL de AMD ya instaladas) o si no
/// FRC, y apaga lo que haya; `FluidezMas` rota apagada → FRC → IA → apagada, y `FluidezMenos` va
/// al revés sin dar la vuelta.
fn siguiente_modo(actual: ModoFluidez, accion: Accion, ia_lista: bool) -> ModoFluidez {
    use ModoFluidez::{Apagada, Frc, Ia};
    match (accion, actual) {
        (Accion::FluidezMas, Apagada) => Frc,
        (Accion::FluidezMas, Frc) => Ia,
        // Extra: en el menú de mosaicos, Enter rota: tras la IA, apagada.
        (Accion::FluidezMas, Ia) => Apagada,
        (Accion::FluidezMenos, Ia) => Frc,
        (Accion::FluidezMenos, _) => Apagada,
        (_, Apagada) if ia_lista => Ia,
        (_, Apagada) => Frc,
        _ => Apagada,
    }
}

/// Extra: guarda en Ajustes si la fluidez usa la IA (como el modo streamer: en otro hilo).
fn guardar_fsr_fg(v: bool) {
    std::thread::spawn(move || {
        if let Ok(mut s) = chiaki_settings::Settings::open(None) {
            s.set_plus_visor_fsr_fg(v);
            if let Err(e) = s.save() {
                tracing::warn!("capture: could not save the AI frame generation option: {e}");
            }
        }
    });
}

/// Extra: pasa la fluidez a `modo` (lo que había se apaga: FRC y la IA nunca van juntas) y
/// devuelve el aviso. `ia` es la opción de Ajustes (se guarda si cambia); `fluidez_no` e
/// `ia_no`, por qué no hay FRC o IA (para la fila del menú).
fn poner_fluidez(
    modo: ModoFluidez,
    fluidez: &mut Option<Fluidez>,
    fluidez_no: &mut Option<String>,
    ia_no: &mut Option<String>,
    cfg: &mut Config,
    ia: &mut bool,
    gpu: &mut Gpu,
) -> String {
    let antes = *ia;
    *fluidez = None;
    gpu.fuente_rgb = None;
    *ia_no = None;
    cfg.fluidez = modo == ModoFluidez::Frc;
    *ia = modo == ModoFluidez::Ia;
    let aviso = match modo {
        ModoFluidez::Apagada => t!("capture.fluidez.apagada_aviso").to_owned(),
        ModoFluidez::Frc => match Fluidez::nueva(gpu) {
            Ok(f) => {
                *fluidez = Some(f);
                *fluidez_no = None;
                t!("capture.fluidez.encendida").to_owned()
            }
            Err(e) => {
                cfg.fluidez = false;
                *fluidez_no = Some(e.clone());
                e
            }
        },
        ModoFluidez::Ia => {
            *fluidez_no = None;
            match Fluidez::nueva_ia(gpu) {
                Ok(f) => {
                    *fluidez = Some(f);
                    t!("capture.fluidez.ia_encendida").to_owned()
                }
                Err(e) => {
                    *ia_no = Some(t!("capture.fluidez.no_disponible").to_owned());
                    e
                }
            }
        }
    };
    guardar_config(cfg);
    if *ia != antes {
        guardar_fsr_fg(*ia);
    }
    aviso
}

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
        volumen: j
            .get("volumen")
            .and_then(Json::as_u64)
            .map_or(100, |v| v.min(100) as u32),
        estadisticas: j
            .get("estadisticas")
            .and_then(Json::as_bool)
            .unwrap_or(false),
        nitidez: j
            .get("nitidez")
            .and_then(Json::as_u64)
            .map_or(NITIDEZ_INICIAL, |n| n.min(NITIDEZ.len() as u64 - 1) as u8),
        limpio: j.get("limpio").and_then(Json::as_bool).unwrap_or(false),
        fluidez: j.get("fluidez").and_then(Json::as_bool).unwrap_or(false),
        afmf: j.get("afmf").and_then(Json::as_bool).unwrap_or(false),
        // Extra: sin valor guardado, encendidas si la GPU en uso tiene RTX Video.
        rtx_vsr: j
            .get("rtx_vsr")
            .and_then(Json::as_bool)
            .unwrap_or_else(|| chiaki_nvidia::resumen::resumen().rtx_vsr()),
        rtx_hdr: j
            .get("rtx_hdr")
            .and_then(Json::as_bool)
            .unwrap_or_else(|| chiaki_nvidia::resumen::resumen().rtx_hdr()),
        fsr: j.get("fsr").and_then(Json::as_bool).unwrap_or(false),
        aperturas: j.get("aperturas").and_then(Json::as_u64).unwrap_or(0),
        menu_pos: j.get("menu_pos").and_then(Json::as_array).and_then(|v| {
            let x = v.first()?.as_f64()? as f32;
            let y = v.get(1)?.as_f64()? as f32;
            (x.is_finite() && y.is_finite()).then_some((x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)))
        }),
    }
}

fn guardar_config(c: &Config) {
    let j = json!({
        "color": c.color,
        "pantalla_completa": c.pantalla_completa,
        "silencio": c.silencio,
        "volumen": c.volumen,
        "estadisticas": c.estadisticas,
        "nitidez": c.nitidez,
        "limpio": c.limpio,
        "fluidez": c.fluidez,
        "afmf": c.afmf,
        "rtx_vsr": c.rtx_vsr,
        "rtx_hdr": c.rtx_hdr,
        "fsr": c.fsr,
        "aperturas": c.aperturas,
        "menu_pos": c.menu_pos.map(|(x, y)| [x, y]),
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
        // Extra: 1280×720 «a la vista», no en píxeles: a 150 % son 1920×1080 (1:1 con una
        // capturadora 1080p) y sin pasarse del área de trabajo del monitor principal.
        let (ancho, alto) =
            monitor_principal().map_or((1280, 720), |(dpi, trabajo)| tamano_ventana(dpi, trabajo));
        let mut r = RECT {
            left: 0,
            top: 0,
            right: ancho,
            bottom: alto,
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

/// Extra: tamaño de la ventana para un monitor con `dpi` (96 = 100 %) y un área de trabajo de
/// `trabajo` píxeles: 1280×720 a la vista, sin pasar del 90 % del área (manteniendo 16:9).
fn tamano_ventana(dpi: u32, trabajo: (i32, i32)) -> (i32, i32) {
    let escala = dpi.max(96) as f32 / 96.0;
    let (mut w, mut h) = (1280.0 * escala, 720.0 * escala);
    let (tw, th) = (trabajo.0 as f32 * 0.9, trabajo.1 as f32 * 0.9);
    if tw > 0.0 && th > 0.0 {
        let f = (tw / w).min(th / h).min(1.0);
        w *= f;
        h *= f;
    }
    (w.round() as i32, h.round() as i32)
}

/// Extra: DPI efectivo y área de trabajo (ancho, alto) de un monitor.
fn datos_monitor(mon: windows::Win32::Graphics::Gdi::HMONITOR) -> Option<(u32, (i32, i32))> {
    let (mut x, mut y) = (0u32, 0u32);
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: monitor válido; salidas propias del tamaño indicado.
    unsafe {
        GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut x, &mut y).ok()?;
        if !GetMonitorInfoW(mon, &mut info).as_bool() {
            return None;
        }
    }
    let t = info.rcWork;
    Some((x, (t.right - t.left, t.bottom - t.top)))
}

fn monitor_principal() -> Option<(u32, (i32, i32))> {
    // SAFETY: consulta sin efectos.
    let mon = unsafe {
        windows::Win32::Graphics::Gdi::MonitorFromPoint(
            windows::Win32::Foundation::POINT { x: 0, y: 0 },
            windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTOPRIMARY,
        )
    };
    datos_monitor(mon)
}

fn monitor_de(hwnd: HWND) -> Option<(u32, (i32, i32))> {
    // SAFETY: ventana propia.
    datos_monitor(unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) })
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
            // Extra: sin tamaño guardado, el inicial con la escala de este monitor.
            let r = guardada.unwrap_or_else(|| {
                let (w, h) = monitor_de(hwnd)
                    .map_or((1280, 720), |(dpi, trabajo)| tamano_ventana(dpi, trabajo));
                RECT {
                    left: 100,
                    top: 100,
                    right: 100 + w,
                    bottom: 100 + h,
                }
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
/// Extra (diagnóstico del menú): el nombre del programa de la ventana que está al frente, para el
/// log cuando el visor pierde el foco del teclado.
fn programa_en_primer_plano() -> String {
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    // SAFETY: consultas sobre la ventana del frente y su proceso; el handle se cierra.
    unsafe {
        let frente = GetForegroundWindow();
        if frente.is_invalid() {
            return "nothing".into();
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(frente, Some(&mut pid));
        if pid == std::process::id() {
            return "this viewer".into();
        }
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return format!("process {pid}");
        };
        let mut buf = [0u16; 260];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            h,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut n,
        )
        .is_ok();
        let _ = windows::Win32::Foundation::CloseHandle(h);
        if !ok {
            return format!("process {pid}");
        }
        let ruta = String::from_utf16_lossy(&buf[..n as usize]);
        ruta.rsplit('\\').next().unwrap_or(&ruta).to_owned()
    }
}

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

/// Qué aviso mostrar según el estado de la captura. Extra: `fuente`, la consola que llega por
/// la capturadora (su nombre y su consejo de HDCP o del cable).
fn aviso_de_estado(
    estado: &EstadoVideo,
    ultimo: Option<Instant>,
    desde_captura: Instant,
    negro_desde: Option<Instant>,
    ahora: Instant,
    fuente: Fuente,
) -> Option<Aviso> {
    let centro = |t: String| {
        Some(Aviso {
            texto: t,
            centrado: true,
        })
    };
    match estado {
        EstadoVideo::Buscando => centro(t!("capture.senal.buscando").into()),
        EstadoVideo::SinCapturadora => centro(t!("capture.senal.sin_capturadora").into()),
        EstadoVideo::Abriendo(n) => centro(t!("capture.senal.abriendo", nombre = n)),
        EstadoVideo::Error(e) => centro(t!("capture.senal.error", error = e)),
        EstadoVideo::Capturando { modo, .. } => {
            let referencia = ultimo.unwrap_or(desde_captura).max(desde_captura);
            if ahora.duration_since(referencia) >= SIN_SENAL {
                centro(consola::sin_senal(fuente))
            } else if negro_desde.is_some_and(|t| ahora.duration_since(t) >= NEGRO_HDCP) {
                Some(Aviso {
                    texto: consola::hdcp(fuente).into(),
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

/// Sin imagen de la PS5 durante este tiempo (apagada o en reposo) = la grabación se pausa.
const PAUSA_SIN_IMAGEN: Duration = Duration::from_secs(120);
/// Margen para que OBS confirme que paró antes de suponer que alguien la volvió a encender.
const MARGEN_OBS: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CambioGrabacion {
    Pausar,
    Reanudar,
}

/// Grabar solo mientras se juega: para la grabación tras [`PAUSA_SIN_IMAGEN`] sin imagen y la
/// vuelve a poner cuando vuelve la imagen (solo si la paró esto, no si la paró el jugador).
#[derive(Debug, Default)]
struct PausaAuto {
    sin_imagen_desde: Option<Instant>,
    pausada_en: Option<Instant>,
}

impl PausaAuto {
    fn paso(
        &mut self,
        sin_imagen: bool,
        grabando: Option<bool>,
        ahora: Instant,
    ) -> Option<CambioGrabacion> {
        if sin_imagen {
            let desde = *self.sin_imagen_desde.get_or_insert(ahora);
            if self.pausada_en.is_none()
                && grabando == Some(true)
                && ahora.duration_since(desde) >= PAUSA_SIN_IMAGEN
            {
                self.pausada_en = Some(ahora);
                return Some(CambioGrabacion::Pausar);
            }
            return None;
        }
        self.sin_imagen_desde = None;
        let pausada = self.pausada_en?;
        match grabando {
            Some(false) => {
                self.pausada_en = None;
                Some(CambioGrabacion::Reanudar)
            }
            // OBS sigue grabando mucho después de pausar: la encendió el jugador.
            Some(true) if ahora.duration_since(pausada) >= MARGEN_OBS => {
                self.pausada_en = None;
                None
            }
            _ => None,
        }
    }

    /// El jugador tocó «Grabar»: manda lo que decida (y el plazo sin imagen empieza de nuevo).
    fn manual(&mut self) {
        self.pausada_en = None;
        self.sin_imagen_desde = None;
    }
}

/// Discord solo mientras se juega (como GTA-VI-RPC con la conexión de Remote Play): se
/// muestra al llegar la imagen de la PS5 y se quita tras [`PAUSA_SIN_IMAGEN`] sin ella.
#[derive(Debug, Default)]
struct PresenciaAuto {
    visible: bool,
    sin_imagen_desde: Option<Instant>,
}

impl PresenciaAuto {
    /// `Some(true)`: publicar; `Some(false)`: quitar.
    fn paso(&mut self, sin_imagen: bool, ahora: Instant) -> Option<bool> {
        if !sin_imagen {
            self.sin_imagen_desde = None;
            if self.visible {
                return None;
            }
            self.visible = true;
            return Some(true);
        }
        let desde = *self.sin_imagen_desde.get_or_insert(ahora);
        if self.visible && ahora.duration_since(desde) >= PAUSA_SIN_IMAGEN {
            self.visible = false;
            return Some(false);
        }
        None
    }
}

/// ¿No hay imagen de la consola (sin capturadora o sin señal)?
fn sin_imagen(
    estado: &EstadoVideo,
    ultimo: Option<Instant>,
    desde_captura: Instant,
    ahora: Instant,
) -> bool {
    match estado {
        EstadoVideo::Capturando { .. } => {
            let referencia = ultimo.unwrap_or(desde_captura).max(desde_captura);
            ahora.duration_since(referencia) >= SIN_SENAL
        }
        _ => true,
    }
}

/// Extra: aplica las opciones de Ajustes al visor (orden de la ventana y pantalla). Returns the
/// notice to show when the user's shader preset couldn't be loaded.
fn aplicar_opciones(
    hwnd: HWND,
    pantalla: &mut Pantalla,
    o: &opciones::Opciones,
) -> Option<String> {
    opciones::poner_encima(hwnd, o.encima);
    chiaki_input::rumble::set_vibracion_otros(o.vibracion, o.fuerza);
    pantalla.gpu.ajuste = o.ajuste;
    pantalla.gpu.hdr_pedido = o.hdr;
    pantalla.gpu.poner_lut(&o.lut.0);
    pantalla.gpu.entero = o.entero;
    pantalla.gpu.retro = o.retro;
    pantalla.vsync = o.vsync;
    pantalla.gpu.fsr.borrow_mut().poner_motor(o.escalado);
    // Extra: the user's shader preset, loaded only while it's the filter (and when it changes).
    let ruta = if o.retro.filtro == crate::retro::Filtro::Slang {
        o.slang.0.as_str()
    } else {
        ""
    };
    pantalla
        .gpu
        .poner_slang(ruta)
        .map(|_| t!("retro.slang_error", name = crate::slang::nombre(ruta)))
}

/// Extra: arranca, cambia o para el control local por HTTP según las opciones. Las órdenes se
/// pasan a [`Accion`] y llegan al bucle por `tx`.
fn control_al_dia(
    actual: Option<chiaki_plus::control::Servidor>,
    o: &opciones::Opciones,
    grabar: Option<&'static Grabacion>,
    tx: &std::sync::mpsc::Sender<Accion>,
) -> Option<chiaki_plus::control::Servidor> {
    use chiaki_plus::control::{Cambio, Estado, Orden, Respuesta, Servidor};
    if actual.as_ref().map(Servidor::config) == o.control.as_ref() {
        return actual;
    }
    drop(actual);
    let config = o.control.clone()?;
    let tx = tx.clone();
    let manejar = move |orden: Orden| -> Respuesta {
        let accion = match orden {
            Orden::Estado => {
                return Respuesta::Estado(Estado {
                    origen: "capture",
                    grabando: grabar.and_then(Grabacion::grabando),
                    capturas: true,
                    clips: grabar.is_some(),
                    midiendo: chiaki_media::medicion::activa(),
                });
            }
            Orden::Captura => Accion::Captura,
            Orden::Grabar(cambio) => {
                let Some(g) = grabar else {
                    return Respuesta::NoDisponible("recording_unavailable");
                };
                match (cambio, g.grabando()) {
                    (Cambio::Alternar, _)
                    | (Cambio::Empezar, Some(false))
                    | (Cambio::Parar, Some(true)) => Accion::Grabar,
                    (Cambio::Empezar, Some(true)) | (Cambio::Parar, Some(false)) => {
                        return Respuesta::Hecho;
                    }
                    (_, None) => return Respuesta::NoDisponible("recording_state_unknown"),
                }
            }
            Orden::Clip(segundos) => {
                if grabar.is_none() {
                    return Respuesta::NoDisponible("clips_unavailable");
                }
                Accion::ClipDe(
                    segundos
                        .unwrap_or(grabacion::CLIP_POR_DEFECTO)
                        .min(grabacion::BUFER_SEGUNDOS),
                )
            }
            Orden::Informe(minutos) => Accion::InformeDe(minutos),
            Orden::InformeParar => Accion::InformeParar,
            Orden::Marca => Accion::Marca,
        };
        match tx.send(accion) {
            Ok(()) => Respuesta::Hecho,
            Err(_) => Respuesta::NoDisponible("closing"),
        }
    };
    Servidor::iniciar(config, manejar)
        .inspect_err(|e| tracing::warn!("capture: could not start the local control: {e}"))
        .ok()
}

/// Dónde quedan la partida y los clips: la carpeta del perfil de OBS o, sin ella, la de
/// vídeos del usuario (lo que usa OBS de fábrica).
fn carpeta_grabaciones(grabar: Option<&Grabacion>) -> std::path::PathBuf {
    grabar
        .and_then(Grabacion::carpeta)
        .unwrap_or_else(chiaki_plus::carpetas::videos_del_usuario)
}

/// Valor de la fila «Fluidez AMD»: apagada, «30 → 60 fps», o por qué no está.
fn texto_fluidez(
    activa: bool,
    f: Option<&Fluidez>,
    no: Option<&str>,
    ia: bool,
    ia_no: Option<&str>,
) -> String {
    // Extra: con la IA, «IA · …» (bajando, preparando, el ritmo o por qué no).
    if ia {
        let valor = match (ia_no, f) {
            (Some(n), _) => n.to_owned(),
            (None, Some(f)) => f.progreso().unwrap_or_else(|| texto_ritmo(f)),
            (None, None) => t!("capture.fluidez.activa").to_owned(),
        };
        return t!("capture.fluidez.ia_valor", valor = valor);
    }
    match (activa, f, no) {
        (_, _, Some(_)) => t!("capture.fluidez.no_disponible").to_owned(),
        (true, Some(f), None) => texto_ritmo(f),
        _ => t!("capture.fluidez.apagada").to_owned(),
    }
}

/// Extra: AFMF del driver de AMD (fila del menú). Es un ajuste de toda la tarjeta: el visor lo
/// enciende solo mientras está abierto (ver [`afmf`]).
struct Afmf {
    /// La GPU en uso es AMD y está su driver: hay fila en el menú.
    hay: bool,
    /// Lo encendió el visor: al soltarlo se apaga. `None` si no lo tocó (o ya estaba encendido
    /// en Adrenalin).
    encendido: Option<afmf::Encendido>,
    /// Por qué no se pudo encender.
    no: Option<afmf::Fallo>,
}

impl Afmf {
    fn nuevo() -> Afmf {
        Afmf {
            hay: afmf::hay_driver() && chiaki_nvidia::resumen::resumen().es_amd(),
            encendido: None,
            no: None,
        }
    }

    /// Lo enciende (si no lo estaba); si no se puede, queda anotado por qué.
    fn encender(&mut self) -> Result<(), afmf::Fallo> {
        match afmf::Encendido::encender() {
            Ok(e) => {
                self.encendido = e;
                self.no = None;
                Ok(())
            }
            Err(e) => {
                tracing::warn!("capture: {e}");
                self.no = Some(e.clone());
                Err(e)
            }
        }
    }

    /// Lo deja como en Adrenalin: lo apaga si lo encendió el visor.
    fn soltar(&mut self) {
        self.encendido = None;
        self.no = None;
    }

    /// Valor de la fila (`None` = sin fila).
    fn texto(&self, pedido: bool) -> Option<String> {
        self.hay.then(|| {
            match (&self.no, pedido) {
                (Some(afmf::Fallo::NoDisponible(_)), _) => t!("capture.afmf.no_disponible"),
                (_, true) => t!("capture.afmf.encendido"),
                _ => t!("capture.afmf.adrenalin"),
            }
            .to_owned()
        })
    }
}

/// «60 → 120 fps», «Faltan Hz» o «Activa».
fn texto_ritmo(f: &Fluidez) -> String {
    if f.sin_margen {
        return t!("stream.menu.no_headroom").to_owned();
    }
    match f.fps() {
        Some(fps) => {
            let de = fps.round() as u32;
            t!("capture.fluidez.ritmo", de = de, a = de * f.multiplicador())
        }
        None => t!("capture.fluidez.activa").to_owned(),
    }
}

/// Extra: textos de las filas que dependen de la GPU (fluidez AMD, RTX Video).
fn textos_gpu(
    cfg: &Config,
    fluidez: Option<&Fluidez>,
    fluidez_no: Option<&str>,
    afmf: &Afmf,
    ia: bool,
    ia_no: Option<&str>,
    pantalla: &Pantalla,
) -> TextosGpu {
    let r = pantalla.gpu.rtx.borrow();
    TextosGpu {
        fluidez: texto_fluidez(cfg.fluidez, fluidez, fluidez_no, ia, ia_no),
        afmf: afmf.texto(cfg.afmf),
        rtx_vsr: r.texto_vsr(),
        rtx_hdr: r.texto_hdr(pantalla.monitor_hdr()),
        fsr: pantalla.gpu.fsr.borrow().texto(),
        xess: pantalla.gpu.fsr.borrow().usa_xess(),
        hdr: texto_hdr(pantalla.gpu.hdr_pedido, pantalla.gpu.curva()),
    }
}

/// Extra: la fila «HDR de la capturadora»: lo elegido y, con señal HDR, cuál llega.
fn texto_hdr(p: crate::hdr::Pedido, curva: crate::hdr::Curva) -> String {
    if curva.es_hdr() {
        format!("{} · {}", p.nombre(), curva.nombre())
    } else {
        p.nombre().to_owned()
    }
}

/// Extra: textos de las filas que dependen de la GPU (fluidez AMD, RTX Video).
struct TextosGpu {
    fluidez: String,
    afmf: Option<String>,
    rtx_vsr: String,
    rtx_hdr: String,
    fsr: String,
    /// Extra: amplía con Intel XeSS (nombre de la fila).
    xess: bool,
    hdr: String,
}

/// Lo que muestra el menú rápido.
#[allow(clippy::too_many_arguments)]
fn datos_menu(
    grabar: Option<&Grabacion>,
    streamer: bool,
    mando: Option<&Mando>,
    remote_play: bool,
    cfg: &Config,
    completa: bool,
    confirmar_directo: bool,
    gpu: TextosGpu,
) -> menu::Datos {
    let (m, r) = COLORES[cfg.color];
    menu::Datos {
        clips: grabar.is_some(),
        grabando: grabar.and_then(Grabacion::grabando),
        directo: grabar.and_then(Grabacion::directo).map(|d| d.texto()),
        confirmar_directo,
        carpeta: carpeta_grabaciones(grabar)
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
        streamer,
        mando: mando.map_or(EstadoMando::Apagado, Mando::estado),
        remote_play,
        colores: formato::nombre_color(m, r).to_string(),
        nitidez: chiaki_i18n::t(NITIDEZ[usize::from(cfg.nitidez)].0).to_owned(),
        nitidez_nivel: cfg.nitidez,
        fluidez: gpu.fluidez,
        afmf: gpu.afmf,
        rtx_vsr: gpu.rtx_vsr,
        rtx_hdr: gpu.rtx_hdr,
        fsr: gpu.fsr,
        xess: gpu.xess,
        hdr: gpu.hdr,
        nvidia: chiaki_nvidia::resumen::resumen().es_nvidia(),
        silencio: cfg.silencio,
        volumen: cfg.volumen,
        estadisticas: cfg.estadisticas,
        completa,
        informe: progreso_informe(),
    }
}

/// Extra: la hoja de referencia del mouse como stick (qué hace cada botón y cómo soltarlo).
fn ayuda_raton(p: chiaki_input::raton::Perfil) -> &'static str {
    match p {
        chiaki_input::raton::Perfil::Conducir => t!("raton.ayuda_conducir"),
        _ => t!("raton.ayuda_pie"),
    }
}

/// Extra: «1:23 de 5:00» mientras se mide el informe de rendimiento.
fn progreso_informe() -> Option<String> {
    use chiaki_media::medicion::{progreso, reloj};
    progreso().map(|(va, total)| {
        t!(
            "informe.menu_progreso",
            va = reloj(va),
            total = reloj(total)
        )
    })
}

/// Extra: guarda el informe de rendimiento en otro hilo; el resultado vuelve por `tx`.
fn guardar_informe(
    m: chiaki_media::medicion::Medicion,
    tx: &std::sync::mpsc::Sender<Result<String, String>>,
) {
    let tx = tx.clone();
    std::thread::spawn(move || {
        let r = chiaki_plus::informe::guardar(&m, &chiaki_plus::informe::carpeta())
            .map(|ruta| {
                ruta.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            })
            .map_err(|e| e.to_string());
        let _ = tx.send(r);
    });
}

/// Tiempo para confirmar «Transmitir en directo» (pulsarlo otra vez).
const CONFIRMAR_DIRECTO: Duration = Duration::from_secs(5);

/// Lo que muestran las estadísticas (F4) del último intervalo.
struct Medidas<'a> {
    segundos: f64,
    mostrados: u64,
    latencia: Duration,
    capturados: u64,
    modo: Option<&'a str>,
    grabacion: Option<String>,
    /// Extra: `None` si la consola no tiene Remote Play (no hay línea del control).
    mando: Option<EstadoMando>,
}

/// `1:02:03`.
fn duracion(d: Duration) -> String {
    let s = d.as_secs();
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// Línea de la grabación para las estadísticas.
fn linea_grabacion(grabando: Option<bool>, grabado: Option<Duration>) -> String {
    match (grabando, grabado) {
        (Some(true), Some(d)) => t!("capture.stats.grabando_tiempo", tiempo = duracion(d)),
        (Some(true), None) => t!("capture.stats.grabando").into(),
        (Some(false), _) => t!("capture.stats.sin_grabar").into(),
        (None, _) => t!("capture.stats.grabacion_desconocida").into(),
    }
}

fn texto_stats(m: &Medidas) -> String {
    let fps = |n: u64| {
        if m.segundos > 0.0 {
            n as f64 / m.segundos
        } else {
            0.0
        }
    };
    let ms = if m.mostrados > 0 {
        m.latencia.as_secs_f64() * 1000.0 / m.mostrados as f64
    } else {
        0.0
    };
    let mut l = vec![
        t!(
            "capture.stats.pantalla",
            fps = format!("{:.0}", fps(m.mostrados)),
            ms = format!("{ms:.1}")
        ),
        t!(
            "capture.stats.capturadora",
            fps = format!("{:.0}", fps(m.capturados))
        ),
    ];
    if let Some(t) = m.modo {
        l.push(t.to_owned());
    }
    if let Some(g) = &m.grabacion {
        l.push(g.clone());
    }
    if let Some(mando) = m.mando {
        l.push(t!(
            "capture.stats.mando",
            estado = match mando {
                EstadoMando::Apagado => t!("capture.stats.mando_apagado"),
                EstadoMando::Esperando => t!("capture.stats.mando_esperando"),
                EstadoMando::Conectando => t!("capture.stats.mando_conectando"),
                EstadoMando::Conectado => t!("capture.stats.mando_conectado"),
                EstadoMando::Pausado => t!("capture.stats.mando_pausado"),
            }
        ));
    }
    l.join("\n")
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
    c.volumen.store(cfg.volumen, Ordering::Relaxed);

    let hwnd = crear_ventana().map_err(error)?;
    let mut pantalla = Pantalla::nueva(hwnd).map_err(error)?;
    pantalla.gpu.nitidez = NITIDEZ[usize::from(cfg.nitidez)].1;
    // Extra: RTX Video (NVIDIA) como quedó la última vez.
    {
        let mut r = pantalla.gpu.rtx.borrow_mut();
        r.vsr = cfg.rtx_vsr;
        r.hdr = cfg.rtx_hdr;
    }
    // Extra: AMD FSR 4 como quedó la última vez (apagado de entrada).
    pantalla.gpu.fsr.borrow_mut().pedido = cfg.fsr;
    // Extra: opciones de Ajustes → Extras → Visor de capturadora (se releen si cambian).
    let (mut vigia, mut opciones) = opciones::Vigia::nuevo();
    let aviso_slang = aplicar_opciones(hwnd, &mut pantalla, &opciones);
    // Extra: HDR de 10 bits: el hilo de video pide P010/Y210 antes que 8 bits.
    c.diez_bits
        .store(opciones.hdr.diez_bits(), Ordering::Relaxed);
    // Extra: aviso de batería baja de los mandos (una vez por mando hasta cargarlo).
    let mut avisos_bateria = chiaki_input::bateria::Avisos::default();
    let mut proxima_bateria = Instant::now() + Duration::from_secs(10);
    // Fluidez AMD (F6): se carga AMF si estaba encendida; FRC se crea con el primer fotograma.
    let mut fluidez_no: Option<String> = None;
    // Extra: la fluidez con IA (opción de Ajustes, o ← → en su fila) va en vez de FRC.
    let mut ia_no: Option<String> = None;
    if opciones.fsr_fg && cfg.fluidez {
        cfg.fluidez = false;
        guardar_config(&cfg);
    }
    // Extra: con una RX 9000, las DLL de FSR FG se instalan solas (para que F6 use la IA).
    crate::fluidez_ia::instalar();
    let mut fluidez = if opciones.fsr_fg {
        Fluidez::nueva_ia(&pantalla.gpu)
            .map_err(|e| {
                tracing::info!("capture: AI frame generation unavailable: {e}");
                ia_no = Some(t!("capture.fluidez.no_disponible").to_owned());
            })
            .ok()
    } else if cfg.fluidez {
        Fluidez::nueva(&pantalla.gpu)
            .map_err(|e| fluidez_no = Some(e))
            .ok()
    } else {
        None
    };
    // Extra: AFMF del driver. Si un visor lo dejó encendido al cerrarse de golpe, se apaga; y
    // si quedó pedido en el menú, se enciende mientras este visor esté abierto.
    // Extra: la sesión de la capturadora en el historial (de qué consola es cada clip) y la foto
    // de su portada en Inicio, que saca el visor mientras se juega.
    let sesion_historial = chiaki_plus::sesiones::empezar(chiaki_plus::sesiones::ID_CAPTURA);
    let mut portada = foto::Portada::default();
    let sacando_portada = Arc::new(AtomicBool::new(false));
    afmf::devolver_si_quedo();
    let mut afmf_visor = Afmf::nuevo();
    if cfg.afmf && afmf_visor.hay {
        let _ = afmf_visor.encender();
    }
    // Para mostrar cada imagen de la fluidez a su hora.
    let temporizador = Temporizador::nuevo()
        .inspect_err(|e| tracing::warn!("capture: no high-resolution timer: {e}"))
        .ok();
    // Extra: con FreeSync encendido se presenta sin esperar el refresco fijo (ver `vrr.rs`).
    let mut vrr = super::vrr::Vrr::nuevo();
    // Menú y avisos en una capa que no sale en capturas (OBS, Discord), con los colores del
    // tema de la app (también si es de la comunidad: este proceso los lee por su cuenta; los
    // que no valgan ya quedan en el registro).
    let _ = chiaki_settings::temas::comunidad::cargar();
    let tema = chiaki_settings::temas::buscar(
        &chiaki_settings::Settings::open(None)
            .map(|s| s.plus_tema())
            .unwrap_or_default(),
    );
    // Extra (diagnóstico): el menú abierto en la vuelta anterior, para el log de cada cambio.
    let mut menu_antes = false;
    let mut capa = match Capa::nueva(hwnd, tema) {
        Ok(k) => Some(k),
        Err(e) => {
            tracing::warn!("capture: no private overlay ({e}); notices go on the image");
            None
        }
    };
    let mut menu_rapido = Menu::default();
    // Extra: fila de la barra que se arrastra con el ratón (el volumen) y si falta guardar el
    // volumen (se guarda al soltar, no en cada paso del arrastre).
    let mut arrastre_barra: Option<usize> = None;
    let mut volumen_sin_guardar = false;
    // Extra: el menú arrastrado con el ratón: dónde se apretó y dónde estaba el menú entonces.
    let mut arrastre_menu: Option<(f32, f32, menu::Posicion)> = None;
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
        let v = if op.prueba && std::env::var_os("CHIAKI_PRUEBA_HDR").is_some() {
            std::thread::spawn(move || video::hilo_prueba_hdr(cv))
        } else if op.prueba {
            std::thread::spawn(move || video::hilo_prueba(cv))
        } else {
            std::thread::spawn(move || video::hilo(cv, pref))
        };
        let a = std::thread::spawn(move || audio::hilo(ca));
        (v, a)
    };

    let inicio = Instant::now();
    let mut temporal: Option<(Aviso, Instant)> = aviso_slang.map(|texto| {
        (
            Aviso {
                texto,
                centrado: false,
            },
            Instant::now() + Duration::from_secs(8),
        )
    });
    if !cfg.limpio && cfg.aperturas < APERTURAS_CON_AYUDA {
        temporal = Some((
            Aviso {
                texto: t!("capture.aviso.ayuda").into(),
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
    // Extra: qué consola llega por la capturadora (se confirma al abrirla): nombre en los
    // avisos, consejos, carpeta de las capturas, nombre de los clips y control por Remote Play.
    let mut detras = Consola::de_ajustes(ajustes.as_ref(), op.dispositivo.as_deref());
    chiaki_plus::clips::poner_consola(detras.fuente.etiqueta_archivos());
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
        .map(|s| {
            Presencia::nueva(
                s.plus_discord_app_id(),
                chiaki_plus::presencia::juego_fijo_de(&s.plus_discord_juego()),
            )
        });
    // Se publica al llegar la imagen de la PS5, no al abrir el visor.
    let mut discord = PresenciaAuto::default();
    let mut streamer = ajustes.as_ref().is_some_and(|s| s.streamer_mode());
    // «Transmitir en directo» pulsado una vez: falta la confirmación.
    let mut confirmar_directo: Option<Instant> = None;
    // Mando del PC (8BitDo, Xbox…): maneja el menú y, al pulsar un botón, se conecta a la PS5
    // por Remote Play sin vídeo.
    let mut mando = if op.prueba {
        None
    } else {
        Some(Mando::iniciar(detras.fuente.remote_play()))
    };
    // Extra: y el teclado, si está activado, con las teclas de Remote Play.
    let mut teclado = match (&mando, &ajustes) {
        (Some(m), Some(s)) if m.usa_teclado() => Some(Teclado::desde_ajustes(s)),
        _ => None,
    };
    // Extra: y el mouse como stick (Ajustes › Control › Mouse como mando), junto al teclado.
    let mut raton_juego = chiaki_input::raton::EnJuego::default();
    let mut raton_antes = false;
    // Extra: la curva de la señal de la que ya se avisó (HDR de la capturadora).
    let mut curva_avisada = crate::hdr::Curva::Sdr;
    drop(ajustes);
    let mut espera_previa = false;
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
    // Capturas de pantalla: se hacen en otro hilo y avisan al terminar.
    let (fotos_tx, fotos_rx) = std::sync::mpsc::channel::<Result<foto::Hecha, String>>();
    // Extra: informes de rendimiento guardados (nombre del archivo o el error).
    let (informes_tx, informes_rx) = std::sync::mpsc::channel::<Result<String, String>>();
    // Extra: control local por HTTP (Ajustes → Extras → Control local): sus órdenes llegan por
    // este canal y siguen el mismo camino que las teclas.
    let (control_tx, control_rx) = std::sync::mpsc::channel::<Accion>();
    let mut control = control_al_dia(None, &opciones, grabar, &control_tx);
    // Estadísticas: (desde, mostrados, latencia acumulada, capturados) al empezar el intervalo.
    let mut intervalo = (inicio, 0u64, Duration::ZERO, 0u64);
    let mut stats_txt = String::new();
    let mut pausa = PausaAuto::default();

    while !salir {
        // SAFETY: espera de mensajes/evento con handles válidos.
        unsafe {
            // Con el menú abierto se mira el mando más a menudo.
            let espera = if menu_rapido.abierto { 16 } else { 50 };
            let mut esperas = vec![c.nuevo.0];
            if let Some(k) = &temporizador {
                esperas.push(k.0);
            }
            // Sin temporizador, al menos no dormirse más allá del fotograma pendiente.
            let espera = match fluidez.as_ref().and_then(Fluidez::proximo) {
                Some(t) if temporizador.is_none() => {
                    let ms = t.saturating_duration_since(Instant::now()).as_millis() as u32;
                    espera.min(ms.max(1))
                }
                _ => espera,
            };
            MsgWaitForMultipleObjectsEx(Some(&esperas), espera, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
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
        if let Some(nuevas) = vigia.revisar(ahora)
            && nuevas != opciones
        {
            tracing::info!("capture: new options from Settings: {nuevas:?}");
            let ia_antes = opciones.fsr_fg;
            opciones = nuevas;
            if let Some(texto) = aplicar_opciones(hwnd, &mut pantalla, &opciones) {
                temporal = Some((
                    Aviso {
                        texto,
                        centrado: false,
                    },
                    ahora + Duration::from_secs(8),
                ));
            }
            c.diez_bits
                .store(opciones.hdr.diez_bits(), Ordering::Relaxed);
            control = control_al_dia(control.take(), &opciones, grabar, &control_tx);
            // Extra: la fluidez con IA se encendió o apagó en Ajustes.
            if opciones.fsr_fg != ia_antes {
                let modo = if opciones.fsr_fg {
                    ModoFluidez::Ia
                } else {
                    ModoFluidez::Apagada
                };
                let texto = poner_fluidez(
                    modo,
                    &mut fluidez,
                    &mut fluidez_no,
                    &mut ia_no,
                    &mut cfg,
                    &mut opciones.fsr_fg,
                    &mut pantalla.gpu,
                );
                temporal = Some((
                    Aviso {
                        texto,
                        centrado: false,
                    },
                    ahora + Duration::from_secs(5),
                ));
            }
        }
        let mut repintar = false;
        if ahora >= proxima_bateria {
            proxima_bateria = ahora + Duration::from_secs(10);
            for b in avisos_bateria.nuevas_bajas() {
                tracing::info!("capture: low battery on '{}'", b.nombre);
                if opciones.bateria && !cfg.limpio {
                    temporal = Some((
                        Aviso {
                            texto: t!(
                                "settings.extras.battery_low_body",
                                name = b.nombre,
                                percent = b.porcentaje.unwrap_or(0)
                            ),
                            centrado: false,
                        },
                        ahora + Duration::from_secs(6),
                    ));
                    repintar = true;
                }
            }
        }
        let eventos: Vec<Evento> = EVENTOS.with(|v| std::mem::take(&mut *v.borrow_mut()));
        let confirmando = confirmar_directo.is_some_and(|t| t.elapsed() < CONFIRMAR_DIRECTO);
        let filas = menu::filas_de(
            menu_rapido.pagina,
            &datos_menu(
                grabar,
                streamer,
                mando.as_ref(),
                detras.fuente.remote_play(),
                &cfg,
                completa,
                confirmando,
                textos_gpu(
                    &cfg,
                    fluidez.as_ref(),
                    fluidez_no.as_deref(),
                    &afmf_visor,
                    opciones.fsr_fg,
                    ia_no.as_deref(),
                    &pantalla,
                ),
            ),
        );
        let mut teclas_menu: Vec<TeclaMenu> =
            mando.as_ref().map(Mando::teclas_menu).unwrap_or_default();
        // Extra (diagnóstico): qué abrió o cerró el menú en esta vuelta.
        let mut origen_menu = if teclas_menu.is_empty() { "" } else { "controller" };
        let mut teclado_cambio = false;
        // (acción, pedida desde el menú)
        let mut acciones: Vec<(Accion, bool)> = Vec::new();
        for e in eventos {
            match e {
                Evento::Tamano => {
                    pantalla.redimensionar().map_err(error)?;
                    repintar = true;
                }
                Evento::Repintar => repintar = true,
                Evento::TeclaSuelta { vk } => {
                    teclado_cambio |= teclado.as_mut().is_some_and(|t| t.soltar_vk(vk.0));
                }
                Evento::SinFoco => {
                    teclado_cambio |= teclado.as_mut().is_some_and(Teclado::soltar_todo);
                    // Sin el foco, Tab y los atajos no llegan al visor: quién lo tiene.
                    tracing::info!(
                        "capture: lost keyboard focus (in front now: {})",
                        programa_en_primer_plano()
                    );
                }
                Evento::ConFoco => tracing::info!("capture: keyboard focus back"),
                // Ctrl+Shift+… son los atajos de OBS (grabar, clips): no son para el visor.
                Evento::Tecla {
                    ctrl: true,
                    shift: true,
                    ..
                } => {}
                Evento::Tecla {
                    vk, ctrl, alt, repetida, ..
                } => {
                    // Extra: Ctrl+Alt+M suelta el mouse como stick (o lo vuelve a tomar).
                    if vk == VK_M && ctrl && alt && raton_juego.activo() {
                        let texto = if raton_juego.alternar_suelto() {
                            t!("raton.suelto")
                        } else {
                            t!("raton.vuelto")
                        };
                        temporal = Some((
                            Aviso {
                                texto: texto.to_owned(),
                                centrado: false,
                            },
                            ahora + Duration::from_secs(4),
                        ));
                        continue;
                    }
                    // Teclado → PS5: con el menú cerrado, las teclas del mapa van a la consola.
                    if let Some(t) = teclado.as_mut().filter(|_| !menu_rapido.abierto)
                        && let Some(tecla) = t.para_la_ps5(vk.0, ctrl, alt)
                    {
                        teclado_cambio |= t.apretar(tecla);
                        continue;
                    }
                    // Tab sostenido no abre y cierra sin parar (la repetición de Windows).
                    if vk == VK_TAB && repetida {
                        continue;
                    }
                    // Extra: Ctrl + flechas mueven el menú abierto (como arrastrarlo); se guarda.
                    if menu_rapido.abierto
                        && ctrl
                        && !alt
                        && let Some((dx, dy)) = direccion_de_flecha(vk)
                    {
                        let (w, h) = (pantalla.tam.0 as f32, pantalla.tam.1 as f32);
                        cfg.menu_pos = menu::empujar(w, h, &filas, cfg.menu_pos, dx, dy);
                        guardar_config(&cfg);
                        continue;
                    }
                    let para_menu = if menu_rapido.abierto {
                        tecla_de_menu(vk)
                    } else {
                        (vk == VK_TAB).then_some(TeclaMenu::Alternar)
                    };
                    if let Some(t) = para_menu {
                        origen_menu = if vk == VK_TAB { "Tab" } else { "keyboard" };
                        teclas_menu.push(t);
                    } else if let Some(a) = accion_de_tecla(vk, ctrl, alt, completa) {
                        // Extra: sin NVIDIA, F7 es AMD FSR 4 (la superresolución de esa GPU).
                        let a = if a == Accion::RtxVsr
                            && !chiaki_nvidia::resumen::resumen().es_nvidia()
                        {
                            Accion::Fsr
                        } else {
                            a
                        };
                        acciones.push((a, false));
                    }
                }
                Evento::Raton { x, y, boton } => {
                    let (w, h) = (pantalla.tam.0 as f32, pantalla.tam.1 as f32);
                    let bajo = menu::bajo_raton(w, h, &filas, cfg.menu_pos, x as f32, y as f32);
                    match boton {
                        // Extra: con el mouse como stick, el derecho es L2 (no abre el menú).
                        Some(Boton::Derecho) if !raton_juego.capturado() => {
                            origen_menu = "right click";
                            teclas_menu.push(TeclaMenu::Alternar);
                        }
                        // Extra: la barra del volumen: apretar en ella pone el valor y empieza a
                        // arrastrar; al soltar no cuenta como clic en la fila (que silencia).
                        Some(Boton::Apretar) if menu_rapido.abierto => {
                            if let Some((i, v)) =
                                menu::barra_en(w, h, &filas, cfg.menu_pos, x as f32, y as f32)
                            {
                                menu_rapido.sel = i;
                                arrastre_barra = Some(i);
                                acciones.push((Accion::Volumen(v), true));
                            } else if bajo == menu::BajoRaton::Panel {
                                // Extra: apretar en el título o en un hueco del panel lo arrastra.
                                arrastre_menu = Some((x as f32, y as f32, cfg.menu_pos));
                            }
                        }
                        // Extra: el menú sigue al ratón; al soltar queda ahí (y se guarda).
                        Some(b @ (Boton::Arrastre | Boton::Izquierdo))
                            if menu_rapido.abierto && arrastre_menu.is_some() =>
                        {
                            if let Some((x0, y0, desde)) = arrastre_menu {
                                cfg.menu_pos = menu::mover(
                                    w,
                                    h,
                                    &filas,
                                    desde,
                                    x as f32 - x0,
                                    y as f32 - y0,
                                );
                            }
                            if b == Boton::Izquierdo {
                                arrastre_menu = None;
                                guardar_config(&cfg);
                            }
                        }
                        Some(b @ (Boton::Arrastre | Boton::Izquierdo))
                            if menu_rapido.abierto && arrastre_barra.is_some() =>
                        {
                            let i = arrastre_barra.unwrap_or_default();
                            if b == Boton::Izquierdo {
                                arrastre_barra = None;
                            }
                            if let Some(v) =
                                menu::arrastrar_barra(w, h, &filas, cfg.menu_pos, i, x as f32)
                            {
                                acciones.push((Accion::Volumen(v), true));
                            }
                        }
                        // Un clic en una opción la usa y el menú sigue abierto; lo cierra su ✕
                        // (también desde la página del clip). Fuera del panel no hace nada: así
                        // no desaparece por un clic de más.
                        Some(Boton::Izquierdo) if menu_rapido.abierto => match bajo {
                            menu::BajoRaton::Fila(i) => {
                                menu_rapido.sel = i;
                                acciones.push((menu::al_elegir(filas[i].accion), true));
                            }
                            // Extra: un botón de la nitidez: ese nivel.
                            menu::BajoRaton::Nivel(i, k) => {
                                menu_rapido.sel = i;
                                acciones.push((Accion::NitidezNivel(k), true));
                            }
                            menu::BajoRaton::Cerrar => {
                                origen_menu = "close button";
                                menu_rapido.cerrar();
                            }
                            menu::BajoRaton::Panel | menu::BajoRaton::Fuera => {}
                        },
                        // Extra: con el mouse como stick suelto, un clic en la imagen lo vuelve a
                        // tomar.
                        Some(Boton::Izquierdo) if raton_juego.activo() => {
                            raton_juego.tomar_de_nuevo();
                        }
                        None | Some(Boton::Arrastre) if menu_rapido.abierto => {
                            // Extra: se soltó fuera de la ventana: el arrastre termina ahí.
                            if boton.is_none() {
                                arrastre_barra = None;
                                if arrastre_menu.take().is_some() {
                                    guardar_config(&cfg);
                                }
                            }
                            if let menu::BajoRaton::Fila(i) | menu::BajoRaton::Nivel(i, _) = bajo {
                                menu_rapido.sel = i;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        // Select + LB en el mando: captura de pantalla.
        if chiaki_input::atajos::tomar_captura() {
            acciones.push((Accion::Captura, true));
        }
        // Extra: órdenes del control local (como las teclas).
        acciones.extend(control_rx.try_iter().map(|a| (a, false)));
        for t in teclas_menu {
            if let Some(a) = menu_rapido.tecla(t, &filas) {
                acciones.push((a, true));
            }
        }
        for (accion, desde_menu) in acciones {
            let mut toast: Option<String> = None;
            match accion {
                // F9: pregunta cuántos segundos; F9 otra vez (o Enter) guarda lo elegido.
                Accion::Clip => match (grabar, menu_rapido.duracion_elegida()) {
                    (None, _) => {
                        toast = Some(t!("capture.aviso.clips_prueba").to_owned());
                        menu_rapido.cerrar();
                    }
                    (Some(g), Some(s)) => {
                        g.guardar_clip_de(s);
                        menu_rapido.clip_guardado(s);
                    }
                    (Some(_), None) => menu_rapido.abrir_clip(),
                },
                Accion::ClipDe(s) => {
                    if let Some(g) = grabar {
                        g.guardar_clip_de(s);
                    }
                    // Se cierra el menú para seguir jugando.
                    menu_rapido.clip_guardado(s);
                }
                Accion::Grabar => match grabar {
                    Some(g) => {
                        pausa.manual();
                        g.alternar_grabacion();
                    }
                    None => toast = Some(t!("capture.aviso.grabacion_prueba").to_owned()),
                },
                Accion::Directo => match grabar {
                    Some(g) => {
                        let en_marcha = g.directo().is_some();
                        if confirmar_directo.is_some_and(|t| t.elapsed() < CONFIRMAR_DIRECTO) {
                            confirmar_directo = None;
                            g.alternar_directo();
                            toast = Some(
                                if en_marcha {
                                    t!("capture.aviso.directo_parando")
                                } else {
                                    t!("capture.aviso.directo_empezando")
                                }
                                .to_owned(),
                            );
                        } else {
                            confirmar_directo = Some(Instant::now());
                            toast = Some(
                                if en_marcha {
                                    t!("capture.aviso.directo_confirmar_parar")
                                } else {
                                    t!("capture.aviso.directo_confirmar_empezar")
                                }
                                .to_owned(),
                            );
                        }
                    }
                    None => toast = Some(t!("capture.aviso.directo_prueba").to_owned()),
                },
                Accion::Grabaciones => {
                    let carpeta = carpeta_grabaciones(grabar);
                    toast = Some(match grabacion::abrir_carpeta(&carpeta) {
                        Ok(()) => t!("capture.aviso.grabaciones", carpeta = carpeta.display()),
                        Err(e) => {
                            tracing::warn!("capture: could not open {}: {e}", carpeta.display());
                            t!(
                                "capture.aviso.grabaciones_error",
                                carpeta = carpeta.display()
                            )
                        }
                    });
                }
                Accion::Streamer => {
                    streamer = !streamer;
                    guardar_streamer(streamer);
                    toast = Some(
                        if streamer {
                            t!("capture.aviso.streamer_activado")
                        } else {
                            t!("capture.aviso.streamer_desactivado")
                        }
                        .to_owned(),
                    );
                }
                Accion::Mando => match mando.as_ref() {
                    None => toast = Some(t!("capture.aviso.mando_prueba").to_owned()),
                    Some(m) => match m.estado() {
                        EstadoMando::Apagado => {
                            toast = Some(t!("capture.aviso.mando_activar").to_owned())
                        }
                        EstadoMando::Conectado | EstadoMando::Conectando => m.desconectar(),
                        EstadoMando::Esperando | EstadoMando::Pausado => m.conectar(),
                    },
                },
                // Extra: HDR de la capturadora (fila de «Más ajustes»): la opción siguiente.
                Accion::Hdr => {
                    opciones.hdr = opciones.hdr.siguiente();
                    pantalla.gpu.hdr_pedido = opciones.hdr;
                    c.diez_bits
                        .store(opciones.hdr.diez_bits(), Ordering::Relaxed);
                    guardar_hdr(opciones.hdr);
                    toast = Some(t!("captura_hdr.aviso", nombre = opciones.hdr.nombre()));
                }
                Accion::Colores => {
                    cfg.color = (cfg.color + 1) % COLORES.len();
                    guardar_config(&cfg);
                    let (m, r) = COLORES[cfg.color];
                    toast = Some(t!(
                        "capture.colores.aviso",
                        nombre = formato::nombre_color(m, r)
                    ));
                }
                Accion::Nitidez
                | Accion::NitidezMas
                | Accion::NitidezMenos
                | Accion::NitidezNivel(_) => {
                    cfg.nitidez = nivel_nitidez(cfg.nitidez, accion);
                    let (nombre, valor) = NITIDEZ[usize::from(cfg.nitidez)];
                    pantalla.gpu.nitidez = valor;
                    guardar_config(&cfg);
                    toast = Some(t!("capture.nitidez.aviso", nivel = chiaki_i18n::t(nombre)));
                }
                // F6 enciende la IA (lista en una RX 9000) o FRC, o apaga lo que haya; Enter en
                // su botón rota FRC → IA → nada.
                Accion::Fluidez | Accion::FluidezMas | Accion::FluidezMenos => {
                    let antes = modo_fluidez(cfg.fluidez, opciones.fsr_fg);
                    let modo = siguiente_modo(antes, accion, crate::fluidez_ia::lista());
                    // → otra vez sobre la IA que falló (sin conexión, por ejemplo): reintenta.
                    let reintentar = modo == ModoFluidez::Ia && ia_no.is_some();
                    if modo != antes || reintentar {
                        toast = Some(poner_fluidez(
                            modo,
                            &mut fluidez,
                            &mut fluidez_no,
                            &mut ia_no,
                            &mut cfg,
                            &mut opciones.fsr_fg,
                            &mut pantalla.gpu,
                        ));
                    }
                }
                // Extra: AFMF del driver (solo la fila del menú, con una AMD).
                Accion::Afmf => {
                    cfg.afmf = !cfg.afmf;
                    if cfg.afmf {
                        toast = Some(
                            match afmf_visor.encender() {
                                Ok(()) => t!("capture.afmf.encendido_aviso"),
                                Err(afmf::Fallo::NoDisponible(_)) => {
                                    cfg.afmf = false;
                                    t!("capture.afmf.no_disponible_aviso")
                                }
                                Err(afmf::Fallo::Error(_)) => {
                                    cfg.afmf = false;
                                    t!("capture.afmf.fallo")
                                }
                            }
                            .to_owned(),
                        );
                    } else {
                        afmf_visor.soltar();
                        toast = Some(t!("capture.afmf.adrenalin_aviso").to_owned());
                    }
                    guardar_config(&cfg);
                }
                // Extra: AMD FSR 4 (fila del menú; F7 con una GPU que no es NVIDIA). Al
                // encenderlo se carga ya, para que el aviso diga si esta GPU lo tiene.
                Accion::Fsr => {
                    cfg.fsr = !cfg.fsr;
                    guardar_config(&cfg);
                    let (estado, xess) = {
                        let mut f = pantalla.gpu.fsr.borrow_mut();
                        f.pedido = cfg.fsr;
                        if cfg.fsr {
                            f.cargar(&pantalla.gpu.disp);
                        }
                        (f.estado(), f.usa_xess())
                    };
                    use crate::escalado::Estado as E;
                    // Extra: con Intel XeSS, sus avisos.
                    toast = Some(
                        match (cfg.fsr, estado, xess) {
                            (false, _, false) => t!("capture.fsr.apagado_aviso"),
                            (false, _, true) => t!("capture.fsr.xess_apagado_aviso"),
                            (true, E::NoAmd, _) => t!("capture.fsr.no_amd_aviso"),
                            (true, E::SinFsr4, _) => t!("capture.fsr.sin_fsr4_aviso"),
                            (true, E::Bajando(_), _) => t!("capture.fsr.xess_bajando_aviso"),
                            (true, E::SinXess, _) => t!("capture.fsr.xess_sin_bajar"),
                            (true, E::Fallo, false) => t!("capture.fsr.fallo"),
                            (true, E::Fallo, true) => t!("capture.fsr.xess_fallo"),
                            (true, _, false) => t!("capture.fsr.encendido"),
                            (true, _, true) => t!("capture.fsr.xess_encendido"),
                        }
                        .to_owned(),
                    );
                }
                Accion::RtxVsr | Accion::RtxHdr => {
                    // Extra: RTX Video (NVIDIA).
                    let vsr = accion == Accion::RtxVsr;
                    let activa = if vsr {
                        cfg.rtx_vsr = !cfg.rtx_vsr;
                        cfg.rtx_vsr
                    } else {
                        cfg.rtx_hdr = !cfg.rtx_hdr;
                        cfg.rtx_hdr
                    };
                    {
                        let mut r = pantalla.gpu.rtx.borrow_mut();
                        r.vsr = cfg.rtx_vsr;
                        r.hdr = cfg.rtx_hdr;
                    }
                    guardar_config(&cfg);
                    let es_nvidia = chiaki_nvidia::resumen::resumen().es_nvidia();
                    toast = Some(
                        match (activa, vsr) {
                            (true, _) if !es_nvidia => t!("capture.rtx.no_nvidia_aviso"),
                            (true, true) => t!("capture.rtx.vsr_encendida"),
                            (false, true) => t!("capture.rtx.vsr_apagada_aviso"),
                            (true, false) => t!("capture.rtx.hdr_encendido"),
                            (false, false) => t!("capture.rtx.hdr_apagado_aviso"),
                        }
                        .to_owned(),
                    );
                }
                Accion::Sonido => {
                    cfg.silencio = !cfg.silencio;
                    c.silencio.store(cfg.silencio, Ordering::Relaxed);
                    guardar_config(&cfg);
                    toast = Some(
                        if cfg.silencio {
                            t!("capture.aviso.audio_silenciado")
                        } else {
                            t!("capture.aviso.audio_activado")
                        }
                        .to_owned(),
                    );
                }
                Accion::Captura => {
                    let copia = {
                        let f = bloquear(&c.fotograma);
                        let hay = !f.datos.is_empty()
                            && !sin_imagen(&estado_previo, ultimo_fotograma, desde_captura, ahora);
                        hay.then(|| foto::Copia {
                            datos: f.datos.clone(),
                            sub: f.sub,
                            ancho: f.ancho,
                            alto: f.alto,
                            curva: crate::hdr::curva(opciones.hdr, f.senal, f.sub),
                        })
                    };
                    match copia {
                        None => toast = Some(consola::sin_imagen(detras.fuente)),
                        Some(copia) => {
                            let (m, r) = COLORES[cfg.color];
                            let mat = formato::yuv_a_rgb_para(m, r, copia.sub, copia.curva);
                            let tx = fotos_tx.clone();
                            let ventana = hwnd.0 as isize;
                            let formato = opciones.formato;
                            let etiqueta = detras.fuente.etiqueta_archivos();
                            std::thread::spawn(move || {
                                let _ = tx.send(foto::hacer(copia, mat, ventana, formato, etiqueta));
                            });
                        }
                    }
                }
                // Extra: informe de rendimiento.
                Accion::Informe if chiaki_media::medicion::activa() => {
                    if let Some(m) = chiaki_media::medicion::parar() {
                        guardar_informe(m, &informes_tx);
                    }
                }
                Accion::Informe => menu_rapido.abrir_informe(),
                Accion::InformeParar => {
                    if let Some(m) = chiaki_media::medicion::parar() {
                        guardar_informe(m, &informes_tx);
                    }
                }
                Accion::InformeDe(n) => {
                    let origen = match modo_txt.as_deref() {
                        Some(modo) => format!(
                            "{} · {} · {modo}",
                            t!("ajustes.capturadora"),
                            detras.fuente.etiqueta_archivos()
                        ),
                        None => format!(
                            "{} · {}",
                            t!("ajustes.capturadora"),
                            detras.fuente.etiqueta_archivos()
                        ),
                    };
                    if chiaki_media::medicion::empezar(
                        Duration::from_secs(u64::from(n) * 60),
                        origen,
                    ) {
                        toast = Some(t!("informe.empezado", n = n));
                    }
                    menu_rapido.cerrar();
                }
                Accion::Marca => {
                    toast = Some(match chiaki_media::medicion::marca() {
                        Some((n, t)) => t!(
                            "informe.marca_puesta",
                            n = n,
                            t = chiaki_media::medicion::reloj(t)
                        ),
                        None => t!("informe.marca_sin").to_owned(),
                    });
                }
                Accion::VolumenMas | Accion::VolumenMenos => {
                    cfg.volumen = audio::cambiar_volumen(cfg.volumen, accion == Accion::VolumenMas);
                    c.volumen.store(cfg.volumen, Ordering::Relaxed);
                    // Cambiar el volumen quita el silencio.
                    cfg.silencio = false;
                    c.silencio.store(false, Ordering::Relaxed);
                    guardar_config(&cfg);
                    toast = Some(t!("capture.aviso.volumen", n = cfg.volumen));
                }
                // Extra: desde la barra (clic o arrastre): sin aviso, el valor se ve en la fila.
                Accion::Volumen(v) => {
                    cfg.volumen = v.min(100);
                    c.volumen.store(cfg.volumen, Ordering::Relaxed);
                    cfg.silencio = false;
                    c.silencio.store(false, Ordering::Relaxed);
                    volumen_sin_guardar = true;
                }
                Accion::Estadisticas => {
                    cfg.estadisticas = !cfg.estadisticas;
                    guardar_config(&cfg);
                    toast = Some(
                        if cfg.estadisticas {
                            t!("capture.aviso.estadisticas_visibles")
                        } else {
                            t!("capture.aviso.estadisticas_ocultas")
                        }
                        .to_owned(),
                    );
                }
                Accion::PantallaCompleta | Accion::QuitarPantallaCompleta => {
                    completa = accion == Accion::PantallaCompleta && !completa;
                    pantalla_completa(hwnd, completa, &mut guardada);
                    cfg.pantalla_completa = completa;
                    guardar_config(&cfg);
                }
                Accion::Ayuda => toast = Some(t!("capture.aviso.ayuda").into()),
                // Extra: las páginas del menú.
                Accion::Mas => menu_rapido.abrir_mas(),
                Accion::Volver => menu_rapido.al_principal(),
                Accion::Limpio => {
                    cfg.limpio = !cfg.limpio;
                    guardar_config(&cfg);
                    // Este aviso sale siempre (también al activar el modo limpio).
                    temporal = Some((
                        Aviso {
                            texto: if cfg.limpio {
                                t!("capture.aviso.limpio_activado")
                            } else {
                                t!("capture.aviso.limpio_desactivado")
                            }
                            .into(),
                            centrado: false,
                        },
                        ahora + Duration::from_millis(1500),
                    ));
                }
                Accion::Salir => {
                    // SAFETY: ventana propia.
                    let _ = unsafe { DestroyWindow(hwnd) };
                }
            }
            // Elegido en el menú (clic, Enter o ✕): casi todo deja el menú abierto (ver
            // `menu::cierra_al_elegir`); se cierra con Tab, Esc, B, clic derecho o su botón ✕.
            if desde_menu && menu_rapido.abierto && menu::cierra_al_elegir(accion) {
                menu_rapido.cerrar();
            }
            if let Some(t) = toast.filter(|_| !cfg.limpio || desde_menu) {
                let ms = if t.chars().count() > 70 { 5000 } else { 2500 };
                temporal = Some((
                    Aviso {
                        texto: t,
                        centrado: false,
                    },
                    ahora + Duration::from_millis(ms),
                ));
            }
            repintar = true;
        }
        // Extra: el menú se cerró a medio arrastre, o se soltó la barra: se guarda el volumen.
        if !menu_rapido.abierto {
            arrastre_barra = None;
            if arrastre_menu.take().is_some() {
                guardar_config(&cfg);
            }
        }
        if volumen_sin_guardar && arrastre_barra.is_none() {
            volumen_sin_guardar = false;
            guardar_config(&cfg);
        }
        if menu_rapido.abierto != menu_antes {
            menu_antes = menu_rapido.abierto;
            tracing::info!(
                "capture: quick menu {} ({}, {})",
                if menu_antes { "opened" } else { "closed" },
                if origen_menu.is_empty() { "an option" } else { origen_menu },
                if completa { "fullscreen" } else { "window" }
            );
        }
        if let Some(m) = &mando {
            m.menu_abierto(menu_rapido.abierto);
            if let Some(t) = teclado.as_mut() {
                if menu_rapido.abierto {
                    teclado_cambio |= t.soltar_todo();
                }
                // Extra: el mouse como stick, con la ventana al frente y el menú cerrado; la
                // primera vez, la ayuda del perfil.
                // SAFETY: solo consulta qué ventana está al frente.
                let al_frente =
                    unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() }
                        == hwnd;
                let ventana = (al_frente && !menu_rapido.abierto).then_some(hwnd.0 as isize);
                let (del_raton, avisar) = raton_juego.paso(opciones.raton, ventana, ahora);
                RATON_DENTRO.set(raton_juego.capturado());
                if let Some(p) = avisar {
                    temporal = Some((
                        Aviso {
                            texto: ayuda_raton(p).to_owned(),
                            centrado: false,
                        },
                        ahora + Duration::from_secs(10),
                    ));
                }
                if teclado_cambio || del_raton.is_some() || raton_antes {
                    m.teclado(chiaki_input::combine_states(&[
                        t.estado(),
                        del_raton.unwrap_or_default(),
                    ]));
                }
                raton_antes = del_raton.is_some();
            }
        }
        if op
            .segundos
            .is_some_and(|s| ahora.duration_since(inicio) >= Duration::from_secs(s))
        {
            // SAFETY: ventana propia.
            let _ = unsafe { DestroyWindow(hwnd) };
        }

        // Extra: ¿FreeSync en el monitor de la ventana? (cada 2 s; solo lee el driver).
        if vrr.revisar(hwnd) {
            pantalla.vrr = vrr.activo;
            pantalla.hz_max = vrr.hz;
        }

        // Fotograma nuevo → a la GPU.
        let mut llegada = None;
        {
            let f = bloquear(&c.fotograma);
            if f.secuencia != ultimo_seq {
                ultimo_seq = f.secuencia;
                pantalla.gpu.subir(&f).map_err(error)?;
                // Con la fluidez, las imágenes repetidas no se vuelven a presentar.
                // Extra: con señal HDR, sin fluidez (FRC trabaja en SDR de 8 bits).
                let fuente_hdr = pantalla.gpu.curva().es_hdr();
                let nuevo = match fluidez.as_mut().filter(|_| !fuente_hdr) {
                    Some(fl) => {
                        let (m, r) = COLORES[cfg.color];
                        fl.monitor(hwnd);
                        fl.ajustes = opciones.fluidez;
                        fl.vrr = pantalla.vrr_activo();
                        let mat = pantalla.gpu.matriz(m, r);
                        fl.llega(&mut pantalla.gpu, &f, mat)
                    }
                    None => true,
                };
                if nuevo {
                    llegada = Some(f.llegada);
                }
                ultimo_fotograma = Some(f.llegada);
                negro_desde = if f.negro {
                    negro_desde.or(Some(ahora))
                } else {
                    None
                };
            }
        }
        // Fluidez: cada imagen de la cola a su hora; si FRC falló, se apaga.
        let fuente_hdr = pantalla.gpu.curva().es_hdr();
        if let Some(fl) = fluidez.as_mut().filter(|_| !fuente_hdr) {
            match fl.toca(&mut pantalla.gpu, Instant::now()) {
                Toca::Nada => {}
                Toca::Intermedia => repintar = true,
                // El real cuenta para las estadísticas como si llegara ahora.
                Toca::Real(t) => llegada = Some(t),
            }
            if let (Some(t), Some(k)) = (fl.proximo(), temporizador.as_ref()) {
                k.armar(t.saturating_duration_since(Instant::now()));
            }
            if let Some(e) = fl.fallo.take() {
                // Extra: si fue la IA, la fila dice por qué en corto; la opción queda (al volver
                // a abrir el visor se intenta otra vez).
                match fl.fallo_corto.take() {
                    Some(corto) => ia_no = Some(corto),
                    None => fluidez_no = Some(e.clone()),
                }
                fluidez = None;
                pantalla.gpu.fuente_rgb = None;
                temporal = Some((
                    Aviso {
                        texto: e,
                        centrado: false,
                    },
                    ahora + Duration::from_secs(5),
                ));
                repintar = true;
            }
        }
        let estado = bloquear(&c.estado).clone();
        // Extra: la capturadora que se abrió de verdad dice qué consola es.
        if let EstadoVideo::Abriendo(nombre) | EstadoVideo::Capturando { nombre, .. } = &estado {
            let rp = detras.fuente.remote_play();
            if detras.abierta(nombre) {
                chiaki_plus::clips::poner_consola(detras.fuente.etiqueta_archivos());
                // Con o sin Remote Play cambia el mando (y el teclado, que va por ahí).
                if mando.is_some() && rp != detras.fuente.remote_play() {
                    mando = Some(Mando::iniciar(detras.fuente.remote_play()));
                    if !detras.fuente.remote_play() {
                        teclado = None;
                    }
                }
            }
        }
        if estado != estado_previo {
            if let Some(fl) = fluidez.as_mut() {
                fl.reiniciar();
            }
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
        for a in mando.as_ref().map(Mando::avisos).unwrap_or_default() {
            if !cfg.limpio || a.error {
                temporal = Some((
                    Aviso {
                        texto: a.texto,
                        centrado: false,
                    },
                    ahora + Duration::from_secs(if a.error { 7 } else { 3 }),
                ));
            }
        }
        // Las capturas se piden a propósito: su aviso sale también en modo limpio.
        // Extra: el informe de rendimiento termina solo al cumplirse el tiempo.
        if let Some(m) = chiaki_media::medicion::terminada() {
            guardar_informe(m, &informes_tx);
        }
        for r in informes_rx.try_iter() {
            let texto = match r {
                Ok(nombre) => t!("informe.guardado", name = nombre),
                Err(e) => {
                    tracing::warn!("capture: could not save the performance report: {e}");
                    t!("informe.guardado_error").to_owned()
                }
            };
            temporal = Some((
                Aviso {
                    texto,
                    centrado: false,
                },
                ahora + Duration::from_secs(6),
            ));
        }
        for r in fotos_rx.try_iter() {
            let texto = match r {
                Ok(h) if h.copiada => consola::captura_copiada(detras.fuente),
                Ok(h) => t!(
                    "capture.aviso.captura_guardada",
                    archivo = h.ruta.file_name().unwrap_or_default().to_string_lossy()
                ),
                Err(e) => t!("capture.aviso.captura_error", error = e),
            };
            temporal = Some((
                Aviso {
                    texto,
                    centrado: false,
                },
                ahora + Duration::from_secs(4),
            ));
        }
        if temporal.as_ref().is_some_and(|(_, hasta)| ahora >= *hasta) {
            temporal = None;
        }
        // Grabar solo mientras se juega: sin imagen de la PS5 un rato, la grabación se para y
        // vuelve sola con la imagen (no se graban horas de pantalla negra).
        let sin = sin_imagen(&estado, ultimo_fotograma, desde_captura, ahora);
        // Extra: la portada de la capturadora en Inicio: un cuadro del juego cada tanto (en otro
        // hilo; nunca dos a la vez).
        let jugando = !(sin || ultimo_fotograma.is_none() || negro_desde.is_some());
        if portada.toca(jugando, ahora) && !sacando_portada.swap(true, Ordering::AcqRel) {
            let copia = {
                let f = bloquear(&c.fotograma);
                (!f.datos.is_empty()).then(|| foto::Copia {
                    datos: f.datos.clone(),
                    sub: f.sub,
                    ancho: f.ancho,
                    alto: f.alto,
                    curva: crate::hdr::curva(opciones.hdr, f.senal, f.sub),
                })
            };
            match copia {
                Some(copia) => {
                    let (m, r) = COLORES[cfg.color];
                    let mat = formato::yuv_a_rgb_para(m, r, copia.sub, copia.curva);
                    let sacando = Arc::clone(&sacando_portada);
                    std::thread::spawn(move || {
                        match foto::portada(copia, mat, chiaki_plus::sesiones::ID_CAPTURA) {
                            Ok(r) => tracing::info!("capture: Home cover saved ({})", r.display()),
                            Err(e) => tracing::info!("capture: no Home cover this time: {e}"),
                        }
                        sacando.store(false, Ordering::Release);
                    });
                }
                None => sacando_portada.store(false, Ordering::Release),
            }
        }
        // Discord como GTA-VI-RPC: «Jugando a…» solo mientras hay partida.
        if let Some(p) = &presencia {
            // Solo con fotogramas reales de la PS5 y que no sean negros (reposo, HDCP).
            let sin_partida = sin || ultimo_fotograma.is_none() || negro_desde.is_some();
            match discord.paso(sin_partida, ahora) {
                // Extra: la PS5 o la PS4 se buscan en la red para saber el juego; otra
                // consola (o una que no se sabe) solo se nombra, sin preguntarle a nadie.
                Some(true) => match detras.fuente {
                    f @ (Fuente::Ps5 | Fuente::Ps4) => {
                        p.sesion_iniciada(None, f == Fuente::Ps5, t!("capture.discord.modo").into())
                    }
                    f => p.sesion_otra_consola(
                        f.nombre().map(str::to_owned),
                        t!("capture.discord.modo").into(),
                    ),
                },
                Some(false) => p.sesion_terminada(),
                None => {}
            }
        }
        if let Some(g) = grabar
            && let Some(cambio) = pausa.paso(sin, g.grabando(), ahora)
        {
            g.alternar_grabacion();
            let (registro, texto) = match cambio {
                CambioGrabacion::Pausar => (
                    "no picture from the console: recording paused",
                    consola::grabacion_pausa(detras.fuente),
                ),
                CambioGrabacion::Reanudar => (
                    "picture is back: recording resumed",
                    t!("capture.aviso.grabacion_sigue").to_owned(),
                ),
            };
            tracing::info!("capture: {registro}");
            temporal = Some((
                Aviso {
                    texto,
                    centrado: false,
                },
                ahora + Duration::from_secs(4),
            ));
        }
        // Estadísticas (F4): se recalculan una vez por segundo.
        if cfg.estadisticas && ahora.duration_since(intervalo.0) >= Duration::from_secs(1) {
            let capturados = c.capturados.load(Ordering::Relaxed);
            let grabacion = grabar.map(|g| {
                linea_grabacion(
                    g.grabando(),
                    g.grabando_desde()
                        .and_then(|d| std::time::SystemTime::now().duration_since(d).ok()),
                )
            });
            stats_txt = texto_stats(&Medidas {
                segundos: ahora.duration_since(intervalo.0).as_secs_f64(),
                mostrados: mostrados - intervalo.1,
                latencia: suma_latencia.saturating_sub(intervalo.2),
                capturados: capturados.saturating_sub(intervalo.3),
                modo: modo_txt.as_deref(),
                grabacion,
                mando: detras
                    .fuente
                    .remote_play()
                    .then(|| mando.as_ref().map_or(EstadoMando::Apagado, Mando::estado)),
            });
            intervalo = (ahora, mostrados, suma_latencia, capturados);
        }
        let fuente = detras.fuente;
        let aviso = aviso_de_estado(&estado, ultimo_fotograma, desde_captura, negro_desde, ahora, fuente)
            .filter(|a| a.centrado)
            .or_else(|| temporal.as_ref().map(|(a, _)| a.clone()))
            .or_else(|| {
                aviso_de_estado(&estado, ultimo_fotograma, desde_captura, negro_desde, ahora, fuente)
                    .filter(|_| !cfg.limpio)
            });
        let ocultar = cursor_oculto() && !menu_rapido.abierto;
        if ocultar && !cursor_escondido {
            esconder_cursor_si_toca(hwnd);
        }
        cursor_escondido = ocultar;
        // Menú y avisos: en la capa privada (si no la hay, los avisos van en la imagen). Extra: en
        // pantalla completa, todo dentro de la imagen (la capa no se veía encima; ver
        // `Capa::para_la_imagen`).
        let aviso_en_imagen = match capa.as_mut() {
            Some(k) => {
                let contenido = Contenido {
                    aviso: aviso.clone(),
                    menu_pos: cfg.menu_pos,
                    menu: menu_rapido.abierto.then(|| {
                        (
                            menu::filas_de(
                                menu_rapido.pagina,
                                &datos_menu(
                                    grabar,
                                    streamer,
                                    mando.as_ref(),
                                    detras.fuente.remote_play(),
                                    &cfg,
                                    completa,
                                    confirmando,
                                    textos_gpu(
                                        &cfg,
                                        fluidez.as_ref(),
                                        fluidez_no.as_deref(),
                                        &afmf_visor,
                                        opciones.fsr_fg,
                                        ia_no.as_deref(),
                                        &pantalla,
                                    ),
                                ),
                            ),
                            menu_rapido.sel,
                            menu_rapido.pagina,
                        )
                    }),
                    stats: (cfg.estadisticas && !stats_txt.is_empty()).then(|| stats_txt.clone()),
                    directo: grabar
                        .and_then(Grabacion::directo)
                        .map(|d| format!("● {}", d.texto())),
                };
                let hecho = if completa {
                    match k.para_la_imagen(&contenido) {
                        Ok(Encima::Igual) => Ok(()),
                        Ok(Encima::Nada) => {
                            repintar = true;
                            pantalla.poner_encima(None)
                        }
                        Ok(Encima::Nuevo { pixeles, w, h }) => {
                            repintar = true;
                            pantalla.poner_encima(Some((pixeles, w as u32, h as u32)))
                        }
                        Err(e) => Err(e),
                    }
                } else {
                    if pantalla.hay_encima() {
                        repintar = true;
                        let _ = pantalla.poner_encima(None);
                    }
                    k.mostrar(&contenido)
                };
                if let Err(e) = hecho {
                    tracing::warn!("capture: private overlay failed ({e}); notices on the image");
                    capa = None;
                    let _ = pantalla.poner_encima(None);
                    repintar = true;
                }
                None
            }
            None => aviso.clone(),
        };
        if aviso_en_imagen != aviso_previo {
            aviso_previo = aviso_en_imagen.clone();
            repintar = true;
        }
        // Modo streamer sin imagen: los espectadores ven una pantalla de espera.
        let espera = streamer && sin_imagen(&estado, ultimo_fotograma, desde_captura, ahora);
        if espera != espera_previa {
            espera_previa = espera;
            repintar = true;
        }

        if llegada.is_some() || repintar {
            pantalla.esperar_turno(20);
            let (m, r) = COLORES[cfg.color];
            let mat = pantalla.gpu.matriz(m, r);
            pantalla
                .presentar(
                    mat,
                    espera.then_some(t!("capture.espera.texto")),
                    aviso_en_imagen.as_ref(),
                )
                .map_err(error)?;
            // Extra: aviso cuando llega señal HDR, y cómo se ve.
            let curva = pantalla.gpu.curva();
            if curva != curva_avisada {
                curva_avisada = curva;
                tracing::info!("capture: signal read as {}", curva.nombre());
                if curva.es_hdr() {
                    let texto = if pantalla.gpu.dibujo_hdr() {
                        t!("captura_hdr.en_hdr", curva = curva.nombre())
                    } else {
                        t!("captura_hdr.en_sdr", curva = curva.nombre())
                    };
                    temporal = Some((
                        Aviso {
                            texto,
                            centrado: false,
                        },
                        ahora + Duration::from_secs(5),
                    ));
                }
            }
            if let Some(t) = llegada {
                mostrados += 1;
                let espera = t.elapsed();
                suma_latencia += espera;
                chiaki_media::medicion::cuadro(Some(espera));
            }
        }
    }

    c.parar.store(true, Ordering::Relaxed);
    c.nuevo.senalar();
    // SAFETY: devuelve a Windows el control del apagado de pantalla.
    unsafe {
        SetThreadExecutionState(ES_CONTINUOUS);
    }
    // Extra: AFMF del driver vuelve a como estaba (se apaga si lo encendió el visor).
    afmf_visor.soltar();
    if let Some(inicio) = sesion_historial {
        chiaki_plus::sesiones::terminar(chiaki_plus::sesiones::ID_CAPTURA, inicio);
    }
    if let Some(p) = &presencia {
        p.sesion_terminada();
    }
    // Cierra la sesión del mando (la PS5 sigue encendida).
    drop(mando);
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

    #[test]
    fn ventana_inicial_segun_la_escala() {
        // 100 % en 1080p: 1280×720.
        assert_eq!(tamano_ventana(96, (1920, 1040)), (1280, 720));
        // 4K al 150 %: 1920×1080 píxeles (1:1 con una capturadora 1080p).
        assert_eq!(tamano_ventana(144, (3840, 2088)), (1920, 1080));
        // Pantalla chica: no pasa del 90 % y sigue en 16:9.
        assert_eq!(tamano_ventana(96, (1366, 728)), (1165, 655));
        // Sin datos del monitor: como antes.
        assert_eq!(tamano_ventana(0, (0, 0)), (1280, 720));
    }

    #[test]
    fn estadisticas_legibles() {
        let t = texto_stats(&Medidas {
            segundos: 2.0,
            mostrados: 120,
            latencia: Duration::from_millis(60),
            capturados: 119,
            modo: Some("USB3.0 Video, 1920x1080 a 60 fps YUY2"),
            grabacion: Some(linea_grabacion(Some(true), Some(Duration::from_secs(3725)))),
            mando: Some(EstadoMando::Conectado),
        });
        let l: Vec<&str> = t.lines().collect();
        assert_eq!(l[0], t!("capture.stats.pantalla", fps = 60, ms = "0.5"));
        assert_eq!(l[1], t!("capture.stats.capturadora", fps = 60));
        assert_eq!(l[2], "USB3.0 Video, 1920x1080 a 60 fps YUY2");
        assert_eq!(
            l[3],
            t!("capture.stats.grabando_tiempo", tiempo = "1:02:05")
        );
        assert_eq!(
            l[4],
            t!(
                "capture.stats.mando",
                estado = t!("capture.stats.mando_conectado")
            )
        );
        // Sin fotogramas no divide entre cero; sin grabación no hay línea.
        let t = texto_stats(&Medidas {
            segundos: 0.0,
            mostrados: 0,
            latencia: Duration::ZERO,
            capturados: 0,
            modo: None,
            grabacion: None,
            mando: Some(EstadoMando::Apagado),
        });
        let esperado = [
            t!("capture.stats.pantalla", fps = 0, ms = "0.0"),
            t!("capture.stats.capturadora", fps = 0),
            t!(
                "capture.stats.mando",
                estado = t!("capture.stats.mando_apagado")
            ),
        ];
        assert_eq!(t, esperado.join("\n"));
        assert_eq!(
            linea_grabacion(Some(false), None),
            t!("capture.stats.sin_grabar")
        );
        assert_eq!(
            linea_grabacion(None, None),
            t!("capture.stats.grabacion_desconocida")
        );
    }

    #[test]
    fn teclas_nuevas() {
        assert_eq!(
            accion_de_tecla(VK_F5, false, false, false),
            Some(Accion::Nitidez)
        );
        assert_eq!(
            accion_de_tecla(VK_F12, false, false, false),
            Some(Accion::Captura)
        );
        assert_eq!(
            accion_de_tecla(VK_F4, false, false, false),
            Some(Accion::Estadisticas)
        );
        assert_eq!(
            accion_de_tecla(VK_OEM_PLUS, false, false, false),
            Some(Accion::VolumenMas)
        );
        assert_eq!(
            accion_de_tecla(VK_SUBTRACT, false, false, false),
            Some(Accion::VolumenMenos)
        );
        assert_eq!(tecla_de_menu(VK_LEFT), Some(TeclaMenu::Izquierda));
        // Extra: con Ctrl, las flechas mueven el menú.
        assert_eq!(direccion_de_flecha(VK_LEFT), Some((-1.0, 0.0)));
        assert_eq!(direccion_de_flecha(VK_DOWN), Some((0.0, 1.0)));
        assert_eq!(direccion_de_flecha(VK_TAB), None);
        assert_eq!(tecla_de_menu(VK_RIGHT), Some(TeclaMenu::Derecha));
    }
    use crate::formato::{Modo, Sub};

    #[test]
    fn modos_de_fluidez() {
        use ModoFluidez::{Apagada, Frc, Ia};
        // F6 (o Enter): enciende FRC, o apaga FRC o la IA.
        assert_eq!(siguiente_modo(Apagada, Accion::Fluidez, false), Frc);
        assert_eq!(siguiente_modo(Frc, Accion::Fluidez, false), Apagada);
        assert_eq!(siguiente_modo(Ia, Accion::Fluidez, false), Apagada);
        // ← →: apagada ↔ FRC ↔ IA, sin dar la vuelta.
        assert_eq!(siguiente_modo(Apagada, Accion::FluidezMas, false), Frc);
        assert_eq!(siguiente_modo(Frc, Accion::FluidezMas, false), Ia);
        assert_eq!(siguiente_modo(Ia, Accion::FluidezMas, false), Apagada);
        assert_eq!(siguiente_modo(Ia, Accion::FluidezMenos, false), Frc);
        assert_eq!(siguiente_modo(Frc, Accion::FluidezMenos, false), Apagada);
        assert_eq!(siguiente_modo(Apagada, Accion::FluidezMenos, false), Apagada);
        // Extra: con la IA lista (RX 9000 y DLL de AMD), F6 la enciende; Enter sigue rotando.
        assert_eq!(siguiente_modo(Apagada, Accion::Fluidez, true), Ia);
        assert_eq!(siguiente_modo(Ia, Accion::Fluidez, true), Apagada);
        assert_eq!(siguiente_modo(Frc, Accion::Fluidez, true), Apagada);
        assert_eq!(siguiente_modo(Apagada, Accion::FluidezMas, true), Frc);
        // La IA manda si las dos quedaron encendidas (Ajustes con el visor cerrado).
        assert_eq!(modo_fluidez(true, true), Ia);
        assert_eq!(modo_fluidez(true, false), Frc);
        assert_eq!(modo_fluidez(false, false), Apagada);
    }

    #[test]
    fn niveles_de_nitidez() {
        // F5 / A dan la vuelta; ← → se paran en los extremos.
        assert_eq!(nivel_nitidez(3, Accion::Nitidez), 0);
        assert_eq!(nivel_nitidez(0, Accion::Nitidez), 1);
        assert_eq!(nivel_nitidez(3, Accion::NitidezMas), 3);
        assert_eq!(nivel_nitidez(3, Accion::NitidezNivel(1)), 1);
        assert_eq!(nivel_nitidez(0, Accion::NitidezNivel(9)), 3);
        assert_eq!(nivel_nitidez(0, Accion::NitidezMenos), 0);
        assert_eq!(nivel_nitidez(1, Accion::NitidezMenos), 0);
        assert_eq!(
            NITIDEZ[usize::from(NITIDEZ_INICIAL)].0,
            "capture.nitidez.media"
        );
        // Las claves existen (si no, t() devolvería la propia clave).
        for (clave, _) in NITIDEZ {
            assert_ne!(chiaki_i18n::t(clave), clave);
        }
        assert_eq!(NITIDEZ[0].1, None, "el nivel 0 apaga CAS");
    }

    #[test]
    fn graba_solo_mientras_hay_partida() {
        let t0 = Instant::now();
        let s = |n: u64| t0 + Duration::from_secs(n);
        let mut p = PausaAuto::default();
        // Cortes cortos (menú de reposo, cambio de entrada) no paran nada.
        assert_eq!(p.paso(true, Some(true), s(0)), None);
        assert_eq!(p.paso(true, Some(true), s(119)), None);
        assert_eq!(p.paso(false, Some(true), s(120)), None);
        // 2 min sin imagen grabando: pausa una sola vez.
        assert_eq!(p.paso(true, Some(true), s(200)), None);
        assert_eq!(
            p.paso(true, Some(true), s(320)),
            Some(CambioGrabacion::Pausar)
        );
        assert_eq!(p.paso(true, Some(true), s(321)), None);
        assert_eq!(p.paso(true, Some(false), s(400)), None);
        // Vuelve la imagen: sigue grabando sola.
        assert_eq!(
            p.paso(false, Some(false), s(500)),
            Some(CambioGrabacion::Reanudar)
        );
        assert_eq!(p.paso(false, Some(true), s(501)), None);
    }

    #[test]
    fn discord_solo_mientras_hay_partida() {
        let t0 = Instant::now();
        let s = |n: u64| t0 + Duration::from_secs(n);
        let mut d = PresenciaAuto::default();
        // Visor abierto sin imagen: nada.
        assert_eq!(d.paso(true, s(0)), None);
        assert_eq!(d.paso(true, s(300)), None);
        // Llega la imagen: se publica una vez.
        assert_eq!(d.paso(false, s(301)), Some(true));
        assert_eq!(d.paso(false, s(302)), None);
        // Cortes cortos no la quitan.
        assert_eq!(d.paso(true, s(310)), None);
        assert_eq!(d.paso(false, s(400)), None);
        // 2 min sin imagen (PS5 apagada): se quita, y vuelve con la imagen.
        assert_eq!(d.paso(true, s(500)), None);
        assert_eq!(d.paso(true, s(620)), Some(false));
        assert_eq!(d.paso(true, s(700)), None);
        assert_eq!(d.paso(false, s(701)), Some(true));
    }

    #[test]
    fn la_pausa_respeta_al_jugador() {
        let t0 = Instant::now();
        let s = |n: u64| t0 + Duration::from_secs(n);
        // Sin grabar (la paró el jugador): ni pausa ni reanuda.
        let mut p = PausaAuto::default();
        assert_eq!(p.paso(true, Some(false), s(0)), None);
        assert_eq!(p.paso(true, Some(false), s(500)), None);
        assert_eq!(p.paso(false, Some(false), s(501)), None);
        // Pausada sola, pero el jugador pulsa «Grabar» sin imagen: el plazo empieza de nuevo.
        let mut p = PausaAuto::default();
        p.paso(true, Some(true), s(0));
        assert_eq!(
            p.paso(true, Some(true), s(130)),
            Some(CambioGrabacion::Pausar)
        );
        p.manual();
        assert_eq!(p.paso(true, Some(true), s(140)), None);
        assert_eq!(p.paso(true, Some(true), s(200)), None);
        // Al volver la imagen no se toca lo que eligió.
        assert_eq!(p.paso(false, Some(true), s(210)), None);
        // OBS no llegó a parar (atajo perdido): tras el margen se deja como está.
        let mut p = PausaAuto::default();
        p.paso(true, Some(true), s(0));
        p.paso(true, Some(true), s(120));
        assert_eq!(p.paso(false, Some(true), s(125)), None);
        assert_eq!(p.paso(false, Some(true), s(141)), None);
        assert_eq!(p.paso(false, Some(false), s(150)), None);
    }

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
        let no_se = Fuente::Desconocida;
        assert_eq!(aviso_de_estado(&capt, None, t0, None, s(500), no_se), None);
        let a = aviso_de_estado(&capt, None, t0, None, s(1600), no_se).unwrap();
        assert!(a.centrado && a.texto == consola::sin_senal(no_se));
        // Llegan fotogramas: sin aviso.
        assert_eq!(
            aviso_de_estado(&capt, Some(s(1590)), t0, None, s(1600), no_se),
            None
        );
        // Negro sostenido: pista de HDCP abajo (la de la consola de la capturadora).
        let a = aviso_de_estado(&capt, Some(s(9000)), t0, Some(s(2000)), s(9000), no_se).unwrap();
        assert!(!a.centrado && a.texto == t!("capture.senal.hdcp"));
        let a = aviso_de_estado(&capt, Some(s(9000)), t0, Some(s(2000)), s(9000), Fuente::Ps3)
            .unwrap();
        assert_eq!(a.texto, t!("capture.senal.hdcp_ps3"));
        let a = aviso_de_estado(&capt, None, t0, None, s(1600), Fuente::Xbox).unwrap();
        assert!(a.texto.contains("Xbox") && !a.texto.contains("PS5"));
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
        let a = aviso_de_estado(&mjpg, Some(s(1000)), t0, None, s(1000), no_se).unwrap();
        assert!(!a.centrado && a.texto == t!("capture.modo.mjpg"));
        assert_eq!(
            aviso_de_estado(&mjpg, Some(s(11000)), t0, None, s(11000), no_se),
            None
        );
        assert_eq!(
            aviso_de_estado(&EstadoVideo::SinCapturadora, None, t0, None, t0, no_se)
                .unwrap()
                .texto,
            t!("capture.senal.sin_capturadora")
        );
    }
}
