//! Diálogos de Windows (TaskDialog): preguntar, avisar y una barra de avance mientras se instala.
//! Se ven como los del propio Windows, en su idioma y con el modo oscuro/claro del sistema.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, S_FALSE, S_OK, WPARAM};
use windows::Win32::UI::Controls::{
    TASKDIALOG_BUTTON, TASKDIALOG_FLAGS, TASKDIALOG_NOTIFICATIONS, TASKDIALOGCONFIG,
    TASKDIALOGCONFIG_0, TD_ERROR_ICON, TD_INFORMATION_ICON, TD_WARNING_ICON, TDCBF_CANCEL_BUTTON,
    TDF_ALLOW_DIALOG_CANCELLATION, TDF_CALLBACK_TIMER, TDF_SHOW_MARQUEE_PROGRESS_BAR,
    TDF_SHOW_PROGRESS_BAR, TDF_USE_COMMAND_LINKS, TDF_USE_HICON_MAIN,
    TDF_VERIFICATION_FLAG_CHECKED, TDM_CLICK_BUTTON, TDM_SET_PROGRESS_BAR_MARQUEE,
    TDM_SET_PROGRESS_BAR_POS, TDN_BUTTON_CLICKED, TDN_CREATED, TDN_TIMER, TaskDialogIndirect,
};
use windows::Win32::UI::WindowsAndMessaging::{IDCANCEL, SendMessageW};
use windows::core::{BOOL, HRESULT, PCWSTR};

use crate::sistema;

/// Icono grande del diálogo.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icono {
    App,
    Info,
    Aviso,
    Error,
}

/// Texto UTF-16 terminado en 0 (vive mientras el diálogo esté abierto).
struct Ancho(Vec<u16>);

impl Ancho {
    fn new(s: &str) -> Self {
        Ancho(s.encode_utf16().chain(Some(0)).collect())
    }

    fn p(&self) -> PCWSTR {
        PCWSTR(self.0.as_ptr())
    }
}

/// Lo que se pide al diálogo.
pub struct Dialogo<'a> {
    pub titulo: &'a str,
    pub encabezado: &'a str,
    pub cuerpo: &'a str,
    pub icono: Icono,
    /// Botones propios (id, texto); con `cancelar` se añade el Cancelar de Windows.
    pub botones: &'a [(i32, &'a str)],
    /// Botones como enlaces grandes: lo que va después de `\n` sale debajo, como nota.
    pub enlaces: bool,
    pub cancelar: bool,
    pub por_defecto: i32,
    /// Casilla de abajo (texto, marcada al empezar).
    pub casilla: Option<(&'a str, bool)>,
}

/// Respuesta: botón pulsado (`IDCANCEL` si se cerró) y la casilla.
pub struct Respuesta {
    pub boton: i32,
    pub casilla: bool,
}

fn config<'a>(
    d: &Dialogo<'_>,
    textos: &'a [Ancho; 4],
    botones: &'a [TASKDIALOG_BUTTON],
) -> TASKDIALOGCONFIG {
    let mut flags = TDF_ALLOW_DIALOG_CANCELLATION;
    let icono = match d.icono {
        Icono::App => match sistema::icono_app() {
            Some(h) => {
                flags |= TDF_USE_HICON_MAIN;
                TASKDIALOGCONFIG_0 { hMainIcon: h }
            }
            None => TASKDIALOGCONFIG_0 {
                pszMainIcon: TD_INFORMATION_ICON,
            },
        },
        Icono::Info => TASKDIALOGCONFIG_0 {
            pszMainIcon: TD_INFORMATION_ICON,
        },
        Icono::Aviso => TASKDIALOGCONFIG_0 {
            pszMainIcon: TD_WARNING_ICON,
        },
        Icono::Error => TASKDIALOGCONFIG_0 {
            pszMainIcon: TD_ERROR_ICON,
        },
    };
    if d.casilla.is_some_and(|(_, marcada)| marcada) {
        flags |= TDF_VERIFICATION_FLAG_CHECKED;
    }
    if d.enlaces {
        flags |= TDF_USE_COMMAND_LINKS;
    }
    TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        dwFlags: flags,
        dwCommonButtons: if d.cancelar {
            TDCBF_CANCEL_BUTTON
        } else {
            Default::default()
        },
        pszWindowTitle: textos[0].p(),
        Anonymous1: icono,
        pszMainInstruction: textos[1].p(),
        pszContent: textos[2].p(),
        cButtons: botones.len() as u32,
        pButtons: botones.as_ptr(),
        nDefaultButton: d.por_defecto,
        pszVerificationText: if d.casilla.is_some() {
            textos[3].p()
        } else {
            PCWSTR::null()
        },
        ..Default::default()
    }
}

/// Muestra el diálogo y espera la respuesta.
pub fn mostrar(d: &Dialogo<'_>) -> Respuesta {
    let textos = [
        Ancho::new(d.titulo),
        Ancho::new(d.encabezado),
        Ancho::new(d.cuerpo),
        Ancho::new(d.casilla.map_or("", |(t, _)| t)),
    ];
    let nombres: Vec<Ancho> = d.botones.iter().map(|(_, t)| Ancho::new(t)).collect();
    let botones: Vec<TASKDIALOG_BUTTON> = d
        .botones
        .iter()
        .zip(&nombres)
        .map(|((id, _), n)| TASKDIALOG_BUTTON {
            nButtonID: *id,
            pszButtonText: n.p(),
        })
        .collect();
    let cfg = config(d, &textos, &botones);
    let mut boton = IDCANCEL.0;
    let mut casilla = BOOL(0);
    // SAFETY: `cfg` apunta a `textos`, `nombres` y `botones`, que viven hasta aquí.
    let r = unsafe { TaskDialogIndirect(&cfg, Some(&mut boton), None, Some(&mut casilla)) };
    if r.is_err() {
        boton = IDCANCEL.0;
    }
    Respuesta {
        boton,
        casilla: casilla.as_bool(),
    }
}

/// Aviso con un solo botón (Cerrar).
pub fn avisar(titulo: &str, encabezado: &str, cuerpo: &str, icono: Icono, cerrar: &str) {
    mostrar(&Dialogo {
        titulo,
        encabezado,
        cuerpo,
        icono,
        botones: &[(IDCANCEL.0, cerrar)],
        enlaces: false,
        cancelar: false,
        por_defecto: IDCANCEL.0,
        casilla: None,
    });
}

/// Estado compartido entre el trabajo y la barra de avance.
pub struct Avance {
    /// El paso y sus milésimas (0–1000).
    pub trabajo: crate::flujo::Avance,
    hecho: AtomicBool,
    /// Barra animada sin porcentaje (cuando no se sabe cuánto falta).
    marquesina: bool,
}

unsafe extern "system" fn al_avisar(
    hwnd: HWND,
    msg: TASKDIALOG_NOTIFICATIONS,
    _w: WPARAM,
    _l: LPARAM,
    datos: isize,
) -> HRESULT {
    // SAFETY: `datos` es el `Arc<Avance>` que `con_avance` mantiene vivo mientras el diálogo
    // está abierto.
    let avance = unsafe { &*(datos as *const Avance) };
    let hecho = avance.hecho.load(Ordering::Acquire);
    match msg {
        TDN_CREATED if avance.marquesina => {
            // SAFETY: mensaje al propio diálogo (enciende la animación, 30 ms por paso).
            unsafe {
                SendMessageW(
                    hwnd,
                    TDM_SET_PROGRESS_BAR_MARQUEE.0 as u32,
                    Some(WPARAM(1)),
                    Some(LPARAM(30)),
                );
            }
            S_OK
        }
        TDN_TIMER => {
            let pos = avance.trabajo.milesimas().min(1000) / 10;
            // SAFETY: mensajes al propio diálogo.
            unsafe {
                if !avance.marquesina {
                    SendMessageW(
                        hwnd,
                        TDM_SET_PROGRESS_BAR_POS.0 as u32,
                        Some(WPARAM(pos as usize)),
                        None,
                    );
                }
                if hecho {
                    SendMessageW(
                        hwnd,
                        TDM_CLICK_BUTTON.0 as u32,
                        Some(WPARAM(IDCANCEL.0 as usize)),
                        None,
                    );
                }
            }
            S_OK
        }
        // No se cierra hasta terminar (no se puede dejar media instalación).
        TDN_BUTTON_CLICKED if !hecho => S_FALSE,
        _ => S_OK,
    }
}

/// Hace `trabajo` en otro hilo con un diálogo de avance delante y devuelve su resultado. Con
/// `marquesina` la barra solo se anima (para trabajos que no dicen cuánto les falta).
pub fn con_avance<T: Send + 'static>(
    titulo: &str,
    encabezado: &str,
    cuerpo: &str,
    marquesina: bool,
    trabajo: impl FnOnce(&Avance) -> T + Send + 'static,
) -> T {
    let avance = Arc::new(Avance {
        trabajo: crate::flujo::Avance::default(),
        hecho: AtomicBool::new(false),
        marquesina,
    });
    let del_hilo = Arc::clone(&avance);
    let hilo = std::thread::spawn(move || {
        let r = trabajo(&del_hilo);
        del_hilo.hecho.store(true, Ordering::Release);
        r
    });
    let textos = [
        Ancho::new(titulo),
        Ancho::new(encabezado),
        Ancho::new(cuerpo),
        Ancho::new(""),
    ];
    let d = Dialogo {
        titulo,
        encabezado,
        cuerpo,
        icono: Icono::App,
        botones: &[],
        enlaces: false,
        cancelar: true,
        por_defecto: IDCANCEL.0,
        casilla: None,
    };
    let mut cfg = config(&d, &textos, &[]);
    // TASKDIALOGCONFIG va empaquetada: se lee y se escribe entera (sin referencias al campo).
    // Sin cerrar con Esc ni con la X mientras trabaja.
    let barra = if marquesina {
        TDF_SHOW_MARQUEE_PROGRESS_BAR
    } else {
        TDF_SHOW_PROGRESS_BAR
    };
    let flags = cfg.dwFlags;
    cfg.dwFlags =
        TASKDIALOG_FLAGS((flags | barra | TDF_CALLBACK_TIMER).0 & !TDF_ALLOW_DIALOG_CANCELLATION.0);
    cfg.pfCallback = Some(al_avisar);
    cfg.lpCallbackData = Arc::as_ptr(&avance) as isize;
    // SAFETY: `cfg` apunta a `textos` y a `avance`, que viven hasta que vuelve.
    let r = unsafe { TaskDialogIndirect(&cfg, None, None, None) };
    if r.is_err() {
        // Sin diálogo (raro): se espera igual al trabajo.
        while !avance.hecho.load(Ordering::Acquire) {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
    hilo.join().unwrap_or_else(|p| std::panic::resume_unwind(p))
}
