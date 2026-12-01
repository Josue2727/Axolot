// SPDX-License-Identifier: AGPL-3.0-only
//! Extra: leer el mouse para usarlo como stick (ver [`crate::raton`]), en Windows.
//!
//! Para la cámara hace falta lo que se movió el mouse, no dónde está el puntero (que se frena en
//! el borde de la pantalla). Eso lo da *Raw Input*: un hilo propio con una ventana invisible de
//! solo mensajes (`HWND_MESSAGE`) recibe `WM_INPUT` con el movimiento crudo; la ventana de la app
//! no se toca. Mientras se juega, el puntero queda encerrado en un punto del centro de la ventana
//! (`ClipCursor`) para que los clics no caigan en otra ventana; al soltarlo vuelve a ser libre.
//!
//! Los botones se siguen siempre (para que ninguno quede apretado al volver a la ventana); el
//! movimiento solo se junta mientras está [`Captura::activar`]da.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Input::{
    GetRawInputData, RegisterRawInputDevices, HRAWINPUT, MOUSE_MOVE_ABSOLUTE, RAWINPUT,
    RAWINPUTDEVICE, RAWINPUTHEADER, RIDEV_INPUTSINK, RIDEV_REMOVE, RID_INPUT, RIM_TYPEMOUSE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ClipCursor, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect,
    GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, PostThreadMessageW,
    RegisterClassExW, HWND_MESSAGE, MSG, WINDOW_EX_STYLE, WINDOW_STYLE, WM_INPUT, WM_QUIT,
    WNDCLASSEXW,
};

use crate::raton::boton;

const CLASE: PCWSTR = w!("AxolotRatonCrudo");

/// Lo que comparten el hilo de Raw Input y quien lo usa.
#[derive(Default)]
struct Comun {
    dx: AtomicI32,
    dy: AtomicI32,
    botones: AtomicU8,
    activa: AtomicBool,
}

thread_local! {
    /// El estado de la captura de este hilo (la ventana de mensajes vive en él).
    static COMUN: std::cell::RefCell<Option<Arc<Comun>>> = const { std::cell::RefCell::new(None) };
}

/// La captura del mouse. Al soltarla se suelta el puntero y se para el hilo.
pub struct Captura {
    comun: Arc<Comun>,
    hilo: Option<JoinHandle<()>>,
    id_hilo: u32,
    encerrado: Option<(i32, i32)>,
}

impl Captura {
    /// Arranca el hilo y se registra para el mouse crudo.
    pub fn iniciar() -> std::io::Result<Captura> {
        let comun = Arc::new(Comun::default());
        let c = Arc::clone(&comun);
        let (tx, rx) = std::sync::mpsc::sync_channel::<Result<u32, String>>(1);
        let hilo = std::thread::Builder::new()
            .name("chiaki-raton".into())
            .spawn(move || hilo(c, tx))?;
        match rx.recv() {
            Ok(Ok(id_hilo)) => Ok(Captura {
                comun,
                hilo: Some(hilo),
                id_hilo,
                encerrado: None,
            }),
            Ok(Err(e)) => {
                let _ = hilo.join();
                Err(std::io::Error::other(e))
            }
            Err(_) => {
                let _ = hilo.join();
                Err(std::io::Error::other("the mouse thread ended"))
            }
        }
    }

    /// Juntar el movimiento (`true`) o descartarlo. Al apagarlo se olvida lo juntado.
    pub fn activar(&self, si: bool) {
        if !self.comun.activa.swap(si, Ordering::AcqRel) || si {
            return;
        }
        self.comun.dx.store(0, Ordering::Relaxed);
        self.comun.dy.store(0, Ordering::Relaxed);
    }

    /// Lo que se movió desde la vez anterior y los botones apretados ([`boton`]).
    pub fn tomar(&self) -> (i32, i32, u8) {
        (
            self.comun.dx.swap(0, Ordering::AcqRel),
            self.comun.dy.swap(0, Ordering::AcqRel),
            self.comun.botones.load(Ordering::Acquire),
        )
    }

    /// Encierra el puntero en `centro` (coordenadas de pantalla) o lo suelta (`None`). Se puede
    /// llamar en cada cuadro: Windows lo suelta solo en algunos casos (otra ventana al frente,
    /// Ctrl+Alt+Supr) y así vuelve a quedar encerrado.
    pub fn encerrar(&mut self, centro: Option<(i32, i32)>) {
        match centro {
            Some((x, y)) => {
                let r = RECT {
                    left: x - 1,
                    top: y - 1,
                    right: x + 1,
                    bottom: y + 1,
                };
                // SAFETY: rectángulo válido en la pila durante la llamada.
                if let Err(e) = unsafe { ClipCursor(Some(&r)) } {
                    if self.encerrado.is_none() {
                        tracing::warn!("mouse: could not confine the pointer: {e}");
                    }
                }
                self.encerrado = Some((x, y));
            }
            None => {
                if self.encerrado.take().is_some() {
                    // SAFETY: sin rectángulo = puntero libre.
                    let _ = unsafe { ClipCursor(None) };
                }
            }
        }
    }

    /// ¿Está encerrado el puntero?
    pub fn encerrado(&self) -> bool {
        self.encerrado.is_some()
    }
}

impl Drop for Captura {
    fn drop(&mut self) {
        self.encerrar(None);
        // SAFETY: el hilo tiene cola de mensajes (creó una ventana); WM_QUIT termina su bucle.
        let _ = unsafe { PostThreadMessageW(self.id_hilo, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(h) = self.hilo.take() {
            let _ = h.join();
        }
    }
}

/// La ventana de este proceso que está al frente (como número, para no atar la versión del
/// crate `windows` de quien llama).
pub fn ventana_propia_al_frente() -> Option<isize> {
    // SAFETY: solo consultas sobre la ventana del frente.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        (pid == GetCurrentProcessId()).then_some(hwnd.0 as isize)
    }
}

/// El centro del área de la ventana `hwnd`, en coordenadas de pantalla.
pub fn centro_de(hwnd: isize) -> Option<(i32, i32)> {
    let hwnd = HWND(hwnd as *mut core::ffi::c_void);
    let mut r = RECT::default();
    // SAFETY: `r` vive durante la llamada; una ventana que ya no existe da error.
    unsafe { GetClientRect(hwnd, &mut r) }.ok()?;
    if r.right <= r.left || r.bottom <= r.top {
        return None;
    }
    let mut p = POINT {
        x: (r.left + r.right) / 2,
        y: (r.top + r.bottom) / 2,
    };
    // SAFETY: `p` vive durante la llamada.
    unsafe { ClientToScreen(hwnd, &mut p) }
        .as_bool()
        .then_some((p.x, p.y))
}

fn hilo(comun: Arc<Comun>, listo: std::sync::mpsc::SyncSender<Result<u32, String>>) {
    COMUN.with(|c| *c.borrow_mut() = Some(comun));
    // SAFETY: todo lo de Win32 pasa en este hilo, con la ventana que crea él.
    unsafe {
        let ventana = match crear_ventana() {
            Ok(v) => v,
            Err(e) => {
                let _ = listo.send(Err(format!("could not create the mouse window: {e}")));
                return;
            }
        };
        let dispositivo = RAWINPUTDEVICE {
            // Escritorio genérico › mouse.
            usUsagePage: 0x01,
            usUsage: 0x02,
            // También con otra ventana al frente: así los botones nunca quedan apretados.
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: ventana,
        };
        if let Err(e) =
            RegisterRawInputDevices(&[dispositivo], std::mem::size_of::<RAWINPUTDEVICE>() as u32)
        {
            let _ = DestroyWindow(ventana);
            let _ = listo.send(Err(format!("could not register for raw mouse input: {e}")));
            return;
        }
        let _ = listo.send(Ok(GetCurrentThreadId()));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
        let quitar = RAWINPUTDEVICE {
            usUsagePage: 0x01,
            usUsage: 0x02,
            dwFlags: RIDEV_REMOVE,
            hwndTarget: HWND::default(),
        };
        let _ = RegisterRawInputDevices(&[quitar], std::mem::size_of::<RAWINPUTDEVICE>() as u32);
        let _ = DestroyWindow(ventana);
    }
    COMUN.with(|c| c.borrow_mut().take());
}

unsafe fn crear_ventana() -> windows::core::Result<HWND> {
    let instancia = GetModuleHandleW(None)?;
    let clase = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(proc_ventana),
        hInstance: instancia.into(),
        lpszClassName: CLASE,
        ..Default::default()
    };
    // Una segunda captura en el mismo proceso encuentra la clase ya registrada: no es un error.
    RegisterClassExW(&clase);
    CreateWindowExW(
        WINDOW_EX_STYLE(0),
        CLASE,
        w!(""),
        WINDOW_STYLE(0),
        0,
        0,
        0,
        0,
        HWND_MESSAGE,
        None,
        instancia,
        None,
    )
}

unsafe extern "system" fn proc_ventana(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_INPUT {
        leer(HRAWINPUT(lparam.0 as *mut core::ffi::c_void));
    }
    // También con WM_INPUT: Windows limpia ahí lo que guardó para el mensaje.
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe fn leer(h: HRAWINPUT) {
    let mut raw = RAWINPUT::default();
    let mut tam = std::mem::size_of::<RAWINPUT>() as u32;
    let leidos = GetRawInputData(
        h,
        RID_INPUT,
        Some(&mut raw as *mut RAWINPUT as *mut core::ffi::c_void),
        &mut tam,
        std::mem::size_of::<RAWINPUTHEADER>() as u32,
    );
    if leidos == u32::MAX || leidos == 0 || raw.header.dwType != RIM_TYPEMOUSE.0 {
        return;
    }
    let m = raw.data.mouse;
    let banderas = m.Anonymous.Anonymous.usButtonFlags;
    COMUN.with(|c| {
        let c = c.borrow();
        let Some(c) = c.as_ref() else {
            return;
        };
        let antes = c.botones.load(Ordering::Relaxed);
        let ahora = botones_nuevos(antes, banderas);
        if ahora != antes {
            c.botones.store(ahora, Ordering::Release);
        }
        // Las tabletas y el escritorio remoto mandan posiciones, no movimiento: no sirven acá.
        if c.activa.load(Ordering::Acquire) && m.usFlags.0 & MOUSE_MOVE_ABSOLUTE.0 == 0 {
            c.dx.fetch_add(m.lLastX, Ordering::AcqRel);
            c.dy.fetch_add(m.lLastY, Ordering::AcqRel);
        }
    });
}

/// Los botones después de las banderas de `RAWMOUSE` (`RI_MOUSE_*_DOWN` / `_UP`).
fn botones_nuevos(mut b: u8, banderas: u16) -> u8 {
    for (abajo, arriba, bit) in [
        (0x0001, 0x0002, boton::IZQUIERDO),
        (0x0004, 0x0008, boton::DERECHO),
        (0x0010, 0x0020, boton::MEDIO),
        (0x0040, 0x0080, boton::ATRAS),
        (0x0100, 0x0200, boton::ADELANTE),
    ] {
        if banderas & abajo != 0 {
            b |= bit;
        }
        if banderas & arriba != 0 {
            b &= !bit;
        }
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banderas_de_los_botones() {
        let b = botones_nuevos(0, 0x0001 | 0x0004);
        assert_eq!(b, boton::IZQUIERDO | boton::DERECHO);
        let b = botones_nuevos(b, 0x0002 | 0x0100);
        assert_eq!(b, boton::DERECHO | boton::ADELANTE);
        assert_eq!(botones_nuevos(b, 0), b);
        assert_eq!(botones_nuevos(b, 0x0008 | 0x0200 | 0x0040), boton::ATRAS);
    }

    /// Arranca y para el hilo sin encerrar el puntero (no toca nada de la pantalla).
    #[test]
    fn arranca_y_para() {
        let c = Captura::iniciar().expect("captura");
        c.activar(true);
        let (dx, dy, _) = c.tomar();
        // Sin mover el mouse a propósito: lo que haya, se toma una vez y después es cero.
        let _ = (dx, dy);
        c.activar(false);
        assert_eq!(c.tomar().0, 0);
        assert!(!c.encerrado());
        drop(c);
        // Una segunda vez en el mismo proceso (la clase ya está registrada).
        drop(Captura::iniciar().expect("otra captura"));
    }
}
