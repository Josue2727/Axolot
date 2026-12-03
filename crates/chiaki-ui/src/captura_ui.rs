//! Solo para revisar el diseño (compilaciones de desarrollo en Windows; en la release no hace
//! nada): capturas de la ventana sin mostrarla. Con `AXOLOT_CAPTURA=x.png`:
//!
//! - Los datos van a una carpeta temporal nueva (`axolot-captura-<pid>`), con ajustes inventados:
//!   sin cuentas, sin consolas, sin el `settings.ini` de verdad. Ahí se instala la extensión de
//!   ejemplo (`docs/extensiones/ejemplo`) y se deja otra copiada a mano (dañada), para ver los
//!   estados.
//! - No busca consolas, no abre los mandos ni PSN, no busca actualizaciones, no ajusta el proceso
//!   y no sale la bienvenida.
//! - La ventana se crea escondida, sin marco, sin botón en la barra de tareas y sin activarse, y
//!   se pone casi entera fuera de la pantalla: un solo píxel queda dentro (si no se ve nada de
//!   ella, DirectX no la dibuja). Cuando ya se dibujó, escribe `x.listo` y espera (hasta 20 s) a
//!   que un capturador de fuera (Windows.Graphics.Capture, que sí ve lo que dibuja DirectX) lo
//!   borre; luego se cierra.
//!
//! - `AXOLOT_CAPTURA_PANTALLA`: `extensiones` (por defecto; también con el ejemplo con código),
//!   `capacidades` (el diálogo al instalar el ejemplo), `codigo` (el diálogo al instalar el
//!   ejemplo con código), `actualizar` (el de actualizarlo a una versión que pide algo más y es
//!   de otro autor), `quitar` (el de desinstalar), `apariencia` (Apariencia con el tema del
//!   ejemplo puesto), `inicio` (Inicio con el fondo del ejemplo) o `steam` (Ajustes buscando
//!   «steam»: la sección Steam con lo que hay en la biblioteca de Steam, solo leída) o
//!   `steam-ofrecer` (el diálogo de agregar a Steam que sale una vez después de configurar) u
//!   `openverse` (Settings searching «openverse», with a real Openverse search for
//!   `AXOLOT_CAPTURA_BUSQUEDA`, «pixel art» by default), `novedades` (About, with what's new)
//!   or `novedades-aviso` (the dialog after an update).
//! - `AXOLOT_CAPTURA_IDIOMA`: el idioma de los textos (`de`, `ja`…).
//! - `AXOLOT_CAPTURA_FONDO`: the Home background to use (an id from `crate::fondos`).
//!
//! Lo lanza `capturar-app.ps1` (en el scratchpad de quien revisa), que antes mira que Axolot no
//! esté abierto y que nadie esté usando la PC.

use std::path::PathBuf;
use std::sync::OnceLock;

/// Lo que se pidió capturar.
#[derive(Debug)]
pub struct Pedido {
    pub png: PathBuf,
    pub pantalla: String,
    pub idioma: Option<String>,
    /// La carpeta de datos inventada.
    pub datos: PathBuf,
}

impl Pedido {
    /// El aviso de «ya está dibujada»: lo borra el capturador.
    pub fn marca(&self) -> PathBuf {
        self.png.with_extension("listo")
    }

    /// El título de la ventana (distinto del de la app, para no encontrar otra).
    pub fn titulo(&self) -> String {
        format!("Axolot captura {}", std::process::id())
    }
}

static PEDIDO: OnceLock<Option<Pedido>> = OnceLock::new();

/// El pedido de las variables de entorno (nunca en una compilación de la release ni fuera de
/// Windows).
pub fn pedido() -> Option<&'static Pedido> {
    PEDIDO
        .get_or_init(|| {
            if !cfg!(all(windows, debug_assertions)) {
                return None;
            }
            let png = std::env::var_os("AXOLOT_CAPTURA").filter(|v| !v.is_empty())?;
            Some(Pedido {
                png: png.into(),
                pantalla: std::env::var("AXOLOT_CAPTURA_PANTALLA")
                    .ok()
                    .filter(|v| !v.is_empty())
                    .unwrap_or_else(|| "extensiones".into()),
                idioma: std::env::var("AXOLOT_CAPTURA_IDIOMA")
                    .ok()
                    .filter(|v| !v.is_empty()),
                datos: std::env::temp_dir()
                    .join(format!("axolot-captura-{}", std::process::id())),
            })
        })
        .as_ref()
}

/// La extensión de ejemplo de la guía.
fn ejemplo() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/extensiones/ejemplo")
}

/// El ejemplo con código de la guía.
fn ejemplo_codigo() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/extensiones/ejemplo-codigo/paquete")
}

fn paquete_de(dir: &std::path::Path) -> Option<chiaki_extensiones::Paquete> {
    let bytes = chiaki_extensiones::paquete::empaquetar(dir).ok()?;
    match chiaki_extensiones::paquete::analizar_bytes(&bytes) {
        Ok(p) => Some(p),
        Err(e) => {
            eprintln!("capture: {} is not valid: {e}", dir.display());
            None
        }
    }
}

/// El paquete de ejemplo, ya comprobado (para el diálogo de capacidades).
pub(crate) fn paquete_de_ejemplo() -> Option<chiaki_extensiones::Paquete> {
    paquete_de(&ejemplo())
}

/// El ejemplo con código en una versión nueva que pide algo más y es de otro autor (para el
/// diálogo de actualizar). Se arma en la carpeta de datos inventada.
#[cfg_attr(not(windows), allow(dead_code))]
fn actualizacion_del_ejemplo(datos: &std::path::Path) -> Option<chiaki_extensiones::Paquete> {
    let dir = datos.join("actualizacion");
    let _ = std::fs::remove_dir_all(&dir);
    for f in ["extension.toml", "extension.wasm", "LICENSE", "locales/en.toml", "locales/es-419.toml"] {
        let destino = dir.join(f);
        std::fs::create_dir_all(destino.parent()?).ok()?;
        std::fs::copy(ejemplo_codigo().join(f), destino).ok()?;
    }
    let m = std::fs::read_to_string(dir.join("extension.toml")).ok()?;
    let m = m
        .replace("version = \"1.0.0\"", "version = \"1.1.0\"")
        .replace("autor = \"Josue2727\"", "autor = \"Otra persona\"")
        .replace("capacidades = [\"eventos.sesion\"", "capacidades = [\"eventos.consola\", \"eventos.sesion\"");
    std::fs::write(dir.join("extension.toml"), m).ok()?;
    paquete_de(&dir)
}

/// Antes de leer cualquier ajuste (lo llama `chiaki-app` al empezar): los datos a una carpeta
/// temporal nueva, con el ejemplo instalado y una extensión copiada a mano.
pub fn preparar() {
    let Some(p) = pedido() else {
        return;
    };
    let _ = std::fs::remove_dir_all(&p.datos);
    if let Err(e) = std::fs::create_dir_all(&p.datos) {
        eprintln!("capture: could not create {}: {e}", p.datos.display());
        std::process::exit(2);
    }
    chiaki_settings::app_paths::set_base_override(Some(p.datos.clone()));
    if matches!(p.pantalla.as_str(), "extensiones" | "actualizar") {
        match paquete_de(&ejemplo_codigo()) {
            Some(paquete) => {
                if let Err(e) =
                    chiaki_extensiones::instalar(&paquete, chiaki_extensiones::Origen::Archivo)
                {
                    eprintln!("capture: could not install the code example: {e}");
                }
            }
            None => eprintln!("capture: the code example package is not valid"),
        }
    }
    if !matches!(p.pantalla.as_str(), "capacidades" | "codigo") {
        match paquete_de_ejemplo() {
            Some(paquete) => {
                if let Err(e) =
                    chiaki_extensiones::instalar(&paquete, chiaki_extensiones::Origen::Archivo)
                {
                    eprintln!("capture: could not install the example: {e}");
                }
            }
            None => eprintln!("capture: the example package is not valid"),
        }
    }
    // Una copiada a mano, sin pasar por la app: sale como dañada.
    let a_mano = chiaki_extensiones::carpeta().join("tema-copiado");
    let _ = std::fs::create_dir_all(&a_mano);
    let _ = std::fs::write(
        a_mano.join("extension.toml"),
        "formato = 1\nid = \"tema-copiado\"\nnombre = \"Tema copiado\"\nversion = \"0.3.0\"\n\
         autor = \"Alguien\"\nlicencia = \"MIT\"\ncapacidades = [\"temas\"]\n",
    );
}

/// El HWND de la ventana con el título `titulo` (la de este proceso: el título lleva el pid).
#[cfg(windows)]
fn ventana(titulo: &str) -> Option<isize> {
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    // SAFETY: solo busca una ventana por su título; el HSTRING vive durante la llamada.
    let hwnd = unsafe { FindWindowW(None, &windows::core::HSTRING::from(titulo)) }.ok()?;
    (!hwnd.is_invalid()).then_some(hwnd.0 as isize)
}

/// Muestra la ventana (sin marco) con un solo píxel en la pantalla, encima de todas y sin
/// activarla, con lo de dentro de `ancho × alto` píxeles físicos.
#[cfg(windows)]
fn mostrar_un_pixel(hwnd: isize, ancho: i32, alto: i32) {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, SystemParametersInfoW, HWND_TOPMOST, SPI_GETWORKAREA, SWP_NOACTIVATE,
        SWP_SHOWWINDOW, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    };
    let hwnd = HWND(hwnd as *mut _);
    // SAFETY: la ventana es de este proceso; el RECT es local.
    unsafe {
        let mut trabajo = RECT::default();
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut trabajo as *mut RECT as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            trabajo.right - 1,
            trabajo.bottom - 1,
            ancho,
            alto,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}

/// Pone la ventana con un píxel en la pantalla, abre la pantalla pedida, avisa cuando está
/// dibujada y se cierra cuando el capturador terminó.
#[cfg(windows)]
pub(crate) fn empezar(
    p: &'static Pedido,
    ventana_gpui: gpui::WindowHandle<crate::app::AppShell>,
    shell: gpui::WeakEntity<crate::app::AppShell>,
    ancho: f32,
    alto: f32,
    cx: &mut gpui::App,
) {
    use std::time::Duration;
    cx.spawn(async move |cx| {
        let ejecutor = cx.background_executor().clone();
        let espera = |ms| ejecutor.timer(Duration::from_millis(ms));
        // Fuera del update de gpui: el WM_SIZE que llega al moverla tiene que poder cambiar el
        // tamaño de la vista.
        espera(50).await;
        let escala = ventana_gpui
            .update(cx, |_, window, _| window.scale_factor())
            .unwrap_or(1.0);
        match ventana(&p.titulo()) {
            Some(hwnd) => mostrar_un_pixel(
                hwnd,
                (ancho * escala).round() as i32,
                (alto * escala).round() as i32,
            ),
            None => tracing::warn!("capture: window not found"),
        }
        let _ = shell.update(cx, |shell, cx| {
            // Con el tema o el fondo del ejemplo, como si se hubieran elegido.
            let (tema, fondo) = match p.pantalla.as_str() {
                "apariencia" => (Some("ejemplo-lago:lago"), None),
                "inicio" => (None, Some("ejemplo-lago:noche")),
                _ => (None, None),
            };
            // Extra: `AXOLOT_CAPTURA_FONDO` picks the Home background (a gallery picture, say).
            let fondo_pedido = std::env::var("AXOLOT_CAPTURA_FONDO")
                .ok()
                .filter(|f| !f.is_empty());
            let fondo = fondo_pedido.as_deref().or(fondo);
            {
                let mut s = shell
                    .backend
                    .settings()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                if let Some(t) = tema {
                    s.set_plus_tema(t.to_owned());
                    crate::theme::usar(t);
                }
                if let Some(f) = fondo {
                    s.set_plus_fondo(f.to_owned());
                    crate::fondos::usar(f);
                }
            }
            match p.pantalla.as_str() {
                "apariencia" => crate::pages::settings::abrir_pestana(shell, "apariencia", cx),
                "inicio" => {}
                // La sección Steam (lee la biblioteca de Steam de verdad, sin cambiar nada).
                "steam" => crate::pages::settings::buscar(shell, "steam", cx),
                "openverse" => crate::pages::settings::buscar(shell, "openverse", cx),
                "novedades" => shell.navigate(crate::app::Route::Info, cx),
                "novedades-aviso" => crate::novedades::mostrar(shell, "", cx),
                "steam-ofrecer" => {
                    let perfil = shell.backend.settings().lock().unwrap_or_else(|e| e.into_inner()).current_profile();
                    crate::pages::settings::steam::mostrar_oferta(shell, cx, perfil);
                }
                _ => crate::pages::settings::abrir_pestana(shell, "extensiones", cx),
            }
            match p.pantalla.as_str() {
                "capacidades" | "codigo" | "actualizar" => {
                    let paquete = match p.pantalla.as_str() {
                        "capacidades" => paquete_de_ejemplo(),
                        "codigo" => paquete_de(&ejemplo_codigo()),
                        _ => actualizacion_del_ejemplo(&p.datos),
                    };
                    if let Some(paquete) = paquete {
                        match chiaki_extensiones::instalar::comprobar(&paquete) {
                            Ok(plan) => crate::extensiones::confirmar(shell, paquete, plan, cx),
                            Err(e) => eprintln!("capture: the package can't be installed: {e}"),
                        }
                    }
                }
                "quitar" => crate::extensiones::confirmar_quitar(
                    shell,
                    "ejemplo-lago".into(),
                    "Lago al amanecer".into(),
                    cx,
                ),
                _ => {}
            }
        });
        if p.pantalla == "openverse" {
            // Outside the shell's update: the search updates the shell itself.
            let busqueda = std::env::var("AXOLOT_CAPTURA_BUSQUEDA")
                .ok()
                .filter(|b| !b.trim().is_empty())
                .unwrap_or_else(|| "pixel art".into());
            let _ = cx.update(|cx| {
                crate::pages::settings::personalizar::buscar_en_openverse(&busqueda, cx)
            });
        }
        // Que terminen la transición y las imágenes (Openverse's results and thumbnails take
        // longer).
        espera(if p.pantalla == "openverse" { 10_000 } else { 1500 }).await;
        let marca = p.marca();
        let _ = std::fs::write(&marca, b"listo");
        for _ in 0..200 {
            if !marca.exists() {
                break;
            }
            // Dibuja de nuevo: el capturador necesita cuadros nuevos.
            let _ = cx.update(|cx| cx.refresh_windows());
            espera(100).await;
        }
        let _ = std::fs::remove_file(&marca);
        let _ = cx.update(|cx| cx.quit());
    })
    .detach();
}
