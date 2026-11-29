//! Solo para revisar el diseño (compilaciones de desarrollo): con `AXOLOT_SETUP_CAPTURA=x.png`
//! la ventana se crea escondida, sin marco, sin botón en la barra de tareas y sin activarse, y
//! se pone casi entera fuera de la pantalla: un solo píxel queda dentro, en la esquina de abajo
//! a la derecha del área de trabajo (si no se ve nada de ella, DirectX no la dibuja). Cuando ya
//! se dibujó, escribe `x.listo` y espera (hasta 20 s) a que un capturador de fuera
//! (Windows.Graphics.Capture, que sí ve lo que dibuja DirectX) lo borre; luego se cierra.
//!
//! - `AXOLOT_SETUP_PANTALLA`: `elegir` (por defecto), `aviso`, `instalando`, `permiso`, `obs`,
//!   `obsfallo`, `listo`, `listo-abierto`, `fallo`, `desinstalar`, `desinstalar-abierto`,
//!   `desinstalando`, `desinstalado`.
//! - `AXOLOT_SETUP_PLAN`: cambios al plan separados por comas: `actualizar`, `todos`, `msi`,
//!   `abierto`, `obs` (OBS ya instalado: sin su casilla).
//! - `AXOLOT_SETUP_IDIOMA`: el idioma de los textos (`de`, `ja`…).
//! - `AXOLOT_SETUP_TECLAS`: teclas que se pulsan antes de capturar, separadas por comas
//!   (`tab,tab,shift-tab`…), para ver el foco.
//! - `AXOLOT_SETUP_CARPETA`: la carpeta que se muestra (para las docs: una ruta de ejemplo en
//!   vez de la del usuario que captura, que lleva su nombre).

use std::path::PathBuf;

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_TOPMOST, SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_SHOWWINDOW, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    SetWindowPos, SystemParametersInfoW,
};

/// Lo que se pidió capturar.
#[derive(Debug, Clone)]
pub struct Pedido {
    pub png: PathBuf,
    pub pantalla: String,
    pub plan: Vec<String>,
    pub teclas: Vec<String>,
    /// La carpeta que se muestra en vez de la de verdad.
    pub carpeta: Option<PathBuf>,
}

impl Pedido {
    pub fn plan_tiene(&self, cambio: &str) -> bool {
        self.plan.iter().any(|c| c == cambio)
    }

    /// El aviso de «ya está dibujada»: lo borra el capturador.
    pub fn marca(&self) -> PathBuf {
        self.png.with_extension("listo")
    }
}

/// El pedido de las variables de entorno (nunca en una compilación de la release).
pub fn pedido() -> Option<Pedido> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let png = std::env::var_os("AXOLOT_SETUP_CAPTURA")?;
    if let Ok(i) = std::env::var("AXOLOT_SETUP_IDIOMA") {
        chiaki_i18n::usar(&i);
    }
    Some(Pedido {
        png: png.into(),
        pantalla: std::env::var("AXOLOT_SETUP_PANTALLA").unwrap_or_else(|_| "elegir".into()),
        plan: lista("AXOLOT_SETUP_PLAN"),
        teclas: lista("AXOLOT_SETUP_TECLAS"),
        carpeta: std::env::var_os("AXOLOT_SETUP_CARPETA")
            .filter(|c| !c.is_empty())
            .map(PathBuf::from),
    })
}

fn lista(variable: &str) -> Vec<String> {
    std::env::var(variable)
        .unwrap_or_default()
        .split(',')
        .filter(|c| !c.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Muestra la ventana (sin marco) con un solo píxel en la pantalla, encima de todas y sin
/// activarla, con lo de dentro de `ancho × alto` (en píxeles lógicos, como gpui).
pub fn mostrar_un_pixel(hwnd: isize, ancho: f32, alto: f32) {
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    let hwnd = HWND(hwnd as *mut _);
    // SAFETY: la ventana es de este proceso; el RECT es local.
    unsafe {
        let escala = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
        let mut trabajo = RECT::default();
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut trabajo as *mut RECT as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            trabajo.right - 1,
            trabajo.bottom - 1,
            (ancho * escala).round() as i32,
            (alto * escala).round() as i32,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}
