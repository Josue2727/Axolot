//! La ventana del instalador, con gpui (la misma interfaz que Axolot) y la marca: el ajolote, la
//! paleta «Vice» y las letras Inter y Rubik.
//!
//! - **Instalar**: para quién (solo para mí o todos), dónde, el acceso del escritorio y OBS; la
//!   barra de avance (para todos, Windows pide permiso y otro proceso hace el trabajo, ver
//!   [`flujo::instalar_como_administrador`]); el final con «Abrir Axolot».
//! - **Desinstalar**: lo mismo al revés; espera a que se cierre Axolot.
//! - **Teclado**: Tab y las flechas mueven el foco, Enter o Espacio pulsan, Esc cancela o cierra.
//!
//! Con un lector de pantalla (o con `--clasico`) van los diálogos de Windows, que se leen bien
//! ([`crate::clasico`]). Si la ventana no puede abrirse, también.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{self, TryRecvError};
use std::time::{Duration, Instant};

use chiaki_i18n::t;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Application, AsyncWindowContext, Bounds, ClipboardItem, Context, Div,
    FocusHandle, FontWeight, Hsla, Image, ImageFormat, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, PathPromptOptions, Render, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, TitlebarOptions, WeakEntity, Window,
    ScrollHandle, WindowBounds, WindowOptions, canvas, div, fill, img, linear_color_stop,
    linear_gradient, point, px, relative, rgb, size,
};

use crate::flujo::{self, Avance, ComoAdministrador, Eleccion, Plan};
use crate::marca::{self, Pose, Simbolo, vice};
use crate::sistema::{self, Alcance};
use crate::{VERSION, captura, clasico, instalar, obs, titulo};

const ANCHO: f32 = 820.0;
// Extra: 660 (antes 600) para que al actualizar, con el texto de arriba, se vean las tres
// opciones sin desplazar.
const ALTO: f32 = 660.0;
const ANCHO_HEROE: f32 = 272.0;

/// Lo que hace la ventana.
pub enum Modo {
    Instalar {
        exe: PathBuf,
        plan: Plan,
        sin_accesos: bool,
        sin_registro: bool,
    },
    Desinstalar {
        exe: PathBuf,
        destino: PathBuf,
        alcance: Alcance,
        sin_accesos: bool,
        sin_registro: bool,
    },
}

/// Abre la ventana y espera a que se cierre. Devuelve el código de salida, o `None` si la
/// ventana no pudo abrirse (entonces van los diálogos de Windows).
pub fn ejecutar(modo: Modo) -> Option<i32> {
    let captura = captura::pedido();
    let modo = match &captura {
        Some(c) => con_cambios(modo, c),
        None => modo,
    };
    let salida: Rc<Cell<Option<i32>>> = Rc::new(Cell::new(None));
    let de_gpui = Rc::clone(&salida);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        Application::new().run(move |cx: &mut App| {
            cargar_fuentes(cx);
            let titulo = titulo();
            let fuera = captura.is_some();
            let opciones = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(ANCHO), px(alto_que_entra())),
                    cx,
                ))),
                titlebar: Some(TitlebarOptions {
                    title: Some(titulo.clone().into()),
                    // Para capturar, sin marco: solo lo de dentro.
                    appears_transparent: fuera,
                    ..Default::default()
                }),
                is_resizable: false,
                focus: !fuera,
                show: !fuera,
                // Para capturar: sin botón en la barra de tareas.
                kind: if fuera {
                    gpui::WindowKind::PopUp
                } else {
                    gpui::WindowKind::Normal
                },
                ..Default::default()
            };
            let para_vista = Rc::clone(&de_gpui);
            let demo = captura.clone();
            let abierta = cx.open_window(opciones, move |window, cx| {
                cx.new(|cx| Vista::new(modo, para_vista, demo.as_ref(), window, cx))
            });
            match abierta {
                Ok(ventana) => {
                    if de_gpui.get().is_none() {
                        de_gpui.set(Some(1));
                    }
                    let hwnd = sistema::ventana_del_hilo(&titulo);
                    if let Some(hwnd) = hwnd {
                        sistema::retocar_marco(hwnd, vice::BG, vice::TEXT);
                    }
                    if let (Some(c), Some(hwnd)) = (captura, hwnd) {
                        cx.spawn(async move |cx| {
                            let ejecutor = cx.background_executor().clone();
                            let espera = |ms| ejecutor.timer(Duration::from_millis(ms));
                            // Fuera del update de gpui: el WM_SIZE que llega al moverla tiene
                            // que poder cambiar el tamaño de la vista.
                            espera(50).await;
                            captura::mostrar_un_pixel(hwnd, ANCHO, alto_que_entra());
                            espera(1000).await;
                            // Teclas pedidas (para ver el foco y el desplazamiento).
                            for k in &c.teclas {
                                if let Ok(k) = gpui::Keystroke::parse(k) {
                                    // Sin tomar la vista: la tecla la necesita.
                                    let _ = cx.update_window(ventana.into(), |_, window, cx| {
                                        window.dispatch_keystroke(k, cx);
                                    });
                                }
                                espera(120).await;
                            }
                            espera(500).await;
                            let marca = c.marca();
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
                }
                Err(_) => cx.quit(),
            }
        });
    }));
    match (r, salida.get()) {
        (_, Some(codigo)) => Some(codigo),
        _ => None,
    }
}

/// Para las capturas: el plan con los cambios pedidos (otra versión instalada, el .msi…).
fn con_cambios(modo: Modo, c: &captura::Pedido) -> Modo {
    let Modo::Instalar {
        exe,
        mut plan,
        sin_accesos,
        sin_registro,
    } = modo
    else {
        return modo;
    };
    if c.plan_tiene("todos") {
        plan.alcance = Alcance::Todos;
        plan.destino = plan.destino_para(Alcance::Todos);
    }
    if let Some(carpeta) = &c.carpeta {
        plan.destino = carpeta.clone();
    }
    if c.pantalla.starts_with("desinstalar")
        || c.pantalla == "desinstalando"
        || c.pantalla == "desinstalado"
    {
        return Modo::Desinstalar {
            exe,
            destino: plan.destino,
            alcance: if c.plan_tiene("todos") {
                Alcance::Todos
            } else {
                Alcance::Usuario
            },
            sin_accesos,
            sin_registro,
        };
    }
    if c.plan_tiene("actualizar") || c.plan_tiene("msi") {
        plan.anterior = Some("1.0.0".into());
        plan.alcance_fijo = true;
        plan.destino_fijo = true;
        plan.escritorio = false;
    }
    if c.plan_tiene("msi") {
        plan.msi = Some(sistema::ConMsi {
            codigo: "{00000000-0000-0000-0000-000000000000}".into(),
            alcance: plan.alcance,
            carpeta: Some(plan.destino.clone()),
            version: "1.0.0".into(),
        });
    }
    if c.plan_tiene("abierto") {
        plan.abierto = true;
    }
    Modo::Instalar {
        exe,
        plan,
        sin_accesos,
        sin_registro,
    }
}

/// `ALTO`, o menos si la pantalla es chica (con la barra de título y un margen): lo que no
/// entra se desplaza.
fn alto_que_entra() -> f32 {
    match sistema::alto_de_trabajo() {
        Some(alto) => ALTO.min(alto - 56.0).max(400.0),
        None => ALTO,
    }
}

fn cargar_fuentes(cx: &mut App) {
    let fuentes = [
        marca::INTER_REGULAR,
        marca::INTER_MEDIUM,
        marca::INTER_SEMIBOLD,
        marca::INTER_BOLD,
        marca::RUBIK_SEMIBOLD,
        marca::RUBIK_BOLD,
    ]
    .map(std::borrow::Cow::Borrowed)
    .to_vec();
    // Sin ellas se usa la letra del sistema; nada más.
    let _ = cx.text_system().add_fonts(fuentes);
}

fn color(c: u32) -> Hsla {
    rgb(c).into()
}

fn color_a(c: u32, alfa: f32) -> Hsla {
    let mut h: Hsla = rgb(c).into();
    h.a = alfa;
    h
}

fn imagen(png: Result<Vec<u8>, String>) -> Option<Arc<Image>> {
    png.ok()
        .map(|b| Arc::new(Image::from_bytes(ImageFormat::Png, b)))
}

/// Las imágenes, dibujadas una vez (al doble, para que se vean nítidas con escala).
struct Imagenes {
    ajolote: Option<Arc<Image>>,
    escudo: Option<Arc<Image>>,
    marca: Option<Arc<Image>>,
    listo: Option<Arc<Image>>,
    error: Option<Arc<Image>>,
    aviso: Option<Arc<Image>>,
    aviso_chico: Option<Arc<Image>>,
    info: Option<Arc<Image>>,
    escudo_info: Option<Arc<Image>>,
    escudo_gris: Option<Arc<Image>>,
    carpeta: Option<Arc<Image>>,
}

impl Imagenes {
    fn new() -> Self {
        Imagenes {
            ajolote: imagen(marca::ajolote_png(Pose::Cuerpo, 380, 420)),
            escudo: imagen(marca::simbolo_png(Simbolo::Escudo, vice::ACCENT_TEXT, 36)),
            marca: imagen(marca::simbolo_png(Simbolo::Marca, vice::ACCENT_TEXT, 28)),
            listo: imagen(marca::simbolo_png(Simbolo::Listo, vice::SUCCESS, 96)),
            error: imagen(marca::simbolo_png(Simbolo::Error, vice::DANGER, 96)),
            aviso: imagen(marca::simbolo_png(Simbolo::Aviso, vice::WARN, 96)),
            aviso_chico: imagen(marca::simbolo_png(Simbolo::Aviso, vice::WARN, 36)),
            info: imagen(marca::simbolo_png(Simbolo::Error, vice::INFO, 36)),
            escudo_info: imagen(marca::simbolo_png(Simbolo::Escudo, vice::INFO, 36)),
            escudo_gris: imagen(marca::simbolo_png(Simbolo::Escudo, vice::TEXT_SECONDARY, 28)),
            carpeta: imagen(marca::simbolo_png(Simbolo::Carpeta, vice::TEXT_SECONDARY, 36)),
        }
    }
}

/// En qué pantalla está.
enum Pantalla {
    Elegir,
    Instalando { avance: Arc<Avance> },
    InstalandoObs,
    ObsFallo { detalle: String },
    Listo,
    Fallo {
        encabezado: &'static str,
        detalle: String,
        copiado: bool,
    },
    Desinstalar,
    Desinstalando,
    Desinstalado { texto: String },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Estilo {
    Principal,
    Secundario,
    Peligro,
}

/// Cabecera de cada pantalla: símbolo grande (opcional), título y texto.
struct Cabeza {
    simbolo: Option<Arc<Image>>,
    titulo: SharedString,
    texto: Option<SharedString>,
}

struct Vista {
    modo: Modo,
    pantalla: Pantalla,
    alcance: Alcance,
    destino: PathBuf,
    /// La carpeta la eligió la persona (no cambia al cambiar para quién).
    destino_propio: bool,
    escritorio: bool,
    /// «Actualizar automáticamente al abrir» (empieza con lo que había; nuevo: no).
    actualizar_solo: bool,
    con_obs: bool,
    hay_obs: bool,
    borrar_datos: bool,
    /// Axolot está abierto (al desinstalar se espera).
    abierto: bool,
    /// Un aviso arriba del formulario (Windows no dio permiso).
    aviso: Option<&'static str>,
    en_uso: bool,
    obs_listo: bool,
    salida: Rc<Cell<Option<i32>>>,
    /// Mientras trabaja no se cierra (no se puede dejar media instalación).
    ocupado: Rc<Cell<bool>>,
    foco: FocusHandle,
    enfocar: bool,
    empezo: Instant,
    img: Imagenes,
    /// Lo de en medio, cuando no entra (pantallas chicas, textos largos).
    desplazar: ScrollHandle,
    /// Las partes del formulario (para quién, dónde, opciones): con el teclado, la que tiene el
    /// foco se desplaza hasta verse.
    secciones: [FocusHandle; 3],
}

impl Vista {
    fn new(
        modo: Modo,
        salida: Rc<Cell<Option<i32>>>,
        demo: Option<&captura::Pedido>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let ocupado = Rc::new(Cell::new(false));
        let para_cerrar = Rc::clone(&ocupado);
        window.on_window_should_close(cx, move |_, _| !para_cerrar.get());
        let foco = cx.focus_handle();
        window.focus(&foco);
        let (pantalla, alcance, destino, escritorio, abierto) = match &modo {
            Modo::Instalar { plan, .. } => (
                Pantalla::Elegir,
                plan.alcance,
                plan.destino.clone(),
                plan.escritorio,
                plan.abierto,
            ),
            Modo::Desinstalar {
                destino, alcance, ..
            } => (
                Pantalla::Desinstalar,
                *alcance,
                destino.clone(),
                false,
                instalar::axolot_abierto(destino),
            ),
        };
        let desinstalar = matches!(modo, Modo::Desinstalar { .. });
        let actualizar_solo = !desinstalar && sistema::actualizar_solo_actual(&destino);
        let mut v = Vista {
            modo,
            pantalla,
            alcance,
            destino,
            destino_propio: false,
            escritorio,
            actualizar_solo,
            con_obs: false,
            hay_obs: desinstalar || obs::instalado(),
            borrar_datos: false,
            abierto,
            aviso: None,
            en_uso: false,
            obs_listo: false,
            salida,
            ocupado,
            foco,
            enfocar: false,
            empezo: Instant::now(),
            img: Imagenes::new(),
            desplazar: ScrollHandle::new(),
            secciones: [cx.focus_handle(), cx.focus_handle(), cx.focus_handle()],
        };
        // En las capturas manda la pantalla pedida (si no, lo de «Axolot abierto» se apaga).
        if desinstalar && demo.is_none() {
            v.vigilar_axolot(window, cx);
        }
        if let Some(d) = demo {
            v.demo(d);
        }
        v
    }

    /// Para las capturas: pone la pantalla pedida sin hacer nada de verdad.
    fn demo(&mut self, c: &captura::Pedido) {
        if matches!(self.modo, Modo::Instalar { .. }) {
            self.hay_obs = c.plan_tiene("obs");
        }
        let d = c.pantalla.as_str();
        let avance = |m: u32| {
            let a = Arc::new(Avance::default());
            a.poner(flujo::Paso::Archivos, m);
            a
        };
        self.pantalla = match d {
            "aviso" => {
                self.aviso = Some(t!("setup.no_permission_body"));
                Pantalla::Elegir
            }
            "instalando" => Pantalla::Instalando { avance: avance(420) },
            "permiso" => {
                let a = avance(0);
                a.esperar_permiso(true);
                Pantalla::Instalando { avance: a }
            }
            "obs" => Pantalla::InstalandoObs,
            "obsfallo" => Pantalla::ObsFallo {
                detalle: "winget exited with 0x8A15002B".into(),
            },
            "listo" => {
                self.obs_listo = true;
                Pantalla::Listo
            }
            "listo-abierto" => {
                self.en_uso = true;
                Pantalla::Listo
            }
            "fallo" => Pantalla::Fallo {
                encabezado: t!("setup.failed_heading"),
                detalle: format!(
                    "cannot install to {}: Access is denied. (os error 5)",
                    self.destino.display()
                ),
                copiado: false,
            },
            "desinstalar-abierto" => {
                self.abierto = true;
                Pantalla::Desinstalar
            }
            "desinstalando" => Pantalla::Desinstalando,
            "desinstalado" => Pantalla::Desinstalado {
                texto: clasico::texto_desinstalado(self.alcance, false, &self.destino),
            },
            _ => return,
        };
    }

    fn plan(&self) -> Option<&Plan> {
        match &self.modo {
            Modo::Instalar { plan, .. } => Some(plan),
            Modo::Desinstalar { .. } => None,
        }
    }

    fn ir(&mut self, p: Pantalla, cx: &mut Context<Self>) {
        self.pantalla = p;
        self.enfocar = true;
        cx.notify();
    }

    fn cerrar(&mut self, codigo: i32, cx: &mut Context<Self>) {
        if self.ocupado.get() {
            return;
        }
        self.salida.set(Some(codigo));
        cx.quit();
    }

    fn tecla(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        match k.key.as_ref() {
            "tab" if k.modifiers.shift => self.mover_foco(false, window, cx),
            "tab" => self.mover_foco(true, window, cx),
            "left" | "up" => self.mover_foco(false, window, cx),
            "right" | "down" => self.mover_foco(true, window, cx),
            "escape" => match self.pantalla {
                Pantalla::Elegir | Pantalla::Desinstalar => self.cerrar(1, cx),
                Pantalla::Listo | Pantalla::Desinstalado { .. } => self.cerrar(0, cx),
                Pantalla::Fallo { .. } => self.cerrar(1, cx),
                Pantalla::ObsFallo { .. } => self.ir(Pantalla::Listo, cx),
                _ => {}
            },
            _ => {}
        }
    }

    fn mover_foco(&mut self, adelante: bool, window: &mut Window, cx: &mut Context<Self>) {
        if adelante {
            window.focus_next();
        } else {
            window.focus_prev();
        }
        // Que se vea lo enfocado si quedó fuera (el cuerpo se desplaza; el pie siempre se ve).
        if !matches!(self.pantalla, Pantalla::Elegir) {
            return;
        }
        let Some(plan) = self.plan() else { return };
        // Antes de las secciones van los avisos (ver `elegir`).
        let antes = usize::from(self.aviso.is_some())
            + usize::from(plan.abierto)
            + usize::from(plan.msi.is_some());
        if let Some(i) = self
            .secciones
            .iter()
            .position(|s| s.contains_focused(window, cx))
        {
            self.desplazar.scroll_to_item(antes + i);
            cx.notify();
        }
    }

    // ---- Lo que hacen los botones ----

    fn elegir_alcance(&mut self, a: Alcance, cx: &mut Context<Self>) {
        let Some(plan) = self.plan() else { return };
        if plan.alcance_fijo {
            return;
        }
        let destino = (!self.destino_propio).then(|| plan.destino_para(a));
        self.alcance = a;
        if let Some(d) = destino {
            self.destino = d;
        }
        self.aviso = None;
        cx.notify();
    }

    fn cambiar_carpeta(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(t!("setup.folder_pick_title").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(rutas))) = rx.await else {
                return;
            };
            let Some(elegida) = rutas.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |v, cx| {
                v.destino = con_nombre(&elegida);
                v.destino_propio = true;
                cx.notify();
            });
        })
        .detach();
    }

    fn instalar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Modo::Instalar {
            exe,
            plan,
            sin_accesos,
            sin_registro,
        } = &self.modo
        else {
            return;
        };
        let eleccion = Eleccion {
            alcance: self.alcance,
            destino: self.destino.clone(),
            escritorio: Some(self.escritorio),
            sin_accesos: *sin_accesos,
            sin_registro: *sin_registro,
        };
        let (exe, msi) = (exe.clone(), plan.msi.clone());
        let avance = Arc::new(Avance::default());
        let del_hilo = Arc::clone(&avance);
        // La pregunta de Windows va delante de esta ventana.
        let ventana = sistema::ventana_del_hilo(&titulo());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let r = if eleccion.alcance == Alcance::Todos && !sistema::elevado() {
                flujo::instalar_como_administrador(&eleccion, &del_hilo, ventana)
            } else {
                flujo::instalar_todo(&exe, &eleccion, msi.as_ref(), &del_hilo)
                    .map(ComoAdministrador::Hecho)
            };
            let _ = tx.send(r);
        });
        self.ocupado.set(true);
        self.aviso = None;
        self.ir(Pantalla::Instalando { avance }, cx);
        esperar(window, cx, rx, |v, r, window, cx| {
            v.ocupado.set(false);
            match r {
                Ok(ComoAdministrador::Hecho(en_uso)) => {
                    v.en_uso = en_uso;
                    v.dejar_actualizar_solo();
                    v.salida.set(Some(0));
                    if v.con_obs && !v.hay_obs {
                        v.instalar_obs(window, cx);
                    } else {
                        v.ir(Pantalla::Listo, cx);
                    }
                }
                Ok(ComoAdministrador::SinPermiso) => {
                    v.aviso = Some(t!("setup.no_permission_body"));
                    v.ir(Pantalla::Elegir, cx);
                }
                Err(detalle) => v.ir(
                    Pantalla::Fallo {
                        encabezado: t!("setup.failed_heading"),
                        detalle,
                        copiado: false,
                    },
                    cx,
                ),
            }
        });
    }

    /// Deja «Actualizar automáticamente al abrir» para Axolot (no con `--sin-registro`). Solo
    /// se actualiza solo lo instalado para tu usuario; para todos, Axolot solo avisa.
    fn dejar_actualizar_solo(&self) {
        let Modo::Instalar { sin_registro, .. } = &self.modo else {
            return;
        };
        if *sin_registro || self.alcance != Alcance::Usuario {
            return;
        }
        if let Err(e) = sistema::dejar_actualizar_solo(self.actualizar_solo) {
            eprintln!("axolot-setup: could not save the auto-update choice: {e}");
        }
    }

    fn instalar_obs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(obs::instalar());
        });
        self.ocupado.set(true);
        self.empezo = Instant::now();
        self.ir(Pantalla::InstalandoObs, cx);
        esperar(window, cx, rx, |v, r, _window, cx| {
            v.ocupado.set(false);
            match r {
                Ok(()) => {
                    v.obs_listo = true;
                    v.ir(Pantalla::Listo, cx);
                }
                Err(detalle) => v.ir(Pantalla::ObsFallo { detalle }, cx),
            }
        });
    }

    fn abrir(&mut self, cx: &mut Context<Self>) {
        let _ = sistema::abrir_axolot(&self.destino);
        self.cerrar(0, cx);
    }

    fn desinstalar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Modo::Desinstalar {
            exe,
            destino,
            alcance,
            sin_accesos,
            sin_registro,
        } = &self.modo
        else {
            return;
        };
        if instalar::axolot_abierto(destino) {
            self.abierto = true;
            cx.notify();
            return;
        }
        let (exe, destino, alcance) = (exe.clone(), destino.clone(), *alcance);
        let (sin_accesos, sin_registro) = (*sin_accesos, *sin_registro);
        let borrar_datos = self.borrar_datos && alcance == Alcance::Usuario;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let r = flujo::desinstalar_todo(
                &destino,
                alcance,
                borrar_datos,
                &exe,
                sin_accesos,
                sin_registro,
            )
            .map(|quedan| (quedan, clasico::texto_desinstalado(alcance, borrar_datos, &destino)));
            let _ = tx.send(r);
        });
        self.ocupado.set(true);
        self.empezo = Instant::now();
        self.ir(Pantalla::Desinstalando, cx);
        esperar(window, cx, rx, |v, r, _window, cx| {
            v.ocupado.set(false);
            match r {
                Ok((quedan, texto)) if quedan.is_empty() => {
                    v.salida.set(Some(0));
                    v.ir(Pantalla::Desinstalado { texto }, cx);
                }
                Ok((quedan, _)) => {
                    let lista: Vec<String> =
                        quedan.iter().map(|q| q.display().to_string()).collect();
                    v.ir(
                        Pantalla::Fallo {
                            encabezado: t!("setup.uninstall_failed_heading"),
                            detalle: format!("could not delete:\n{}", lista.join("\n")),
                            copiado: false,
                        },
                        cx,
                    );
                }
                Err(detalle) => v.ir(
                    Pantalla::Fallo {
                        encabezado: t!("setup.uninstall_failed_heading"),
                        detalle,
                        copiado: false,
                    },
                    cx,
                ),
            }
        });
    }

    /// Al desinstalar: cada segundo mira si Axolot sigue abierto (el botón se enciende solo).
    fn vigilar_axolot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(1000))
                    .await;
                let seguir = this.update(cx, |v, cx| {
                    if !matches!(v.pantalla, Pantalla::Desinstalar) {
                        return false;
                    }
                    let abierto = instalar::axolot_abierto(&v.destino);
                    if abierto != v.abierto {
                        v.abierto = abierto;
                        cx.notify();
                    }
                    true
                });
                if !matches!(seguir, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    fn copiar(&mut self, cx: &mut Context<Self>) {
        if let Pantalla::Fallo {
            detalle, copiado, ..
        } = &mut self.pantalla
        {
            cx.write_to_clipboard(ClipboardItem::new_string(detalle.clone()));
            *copiado = true;
            cx.notify();
        }
    }

    // ---- Dibujo ----

    fn heroe(&self) -> impl IntoElement {
        div()
            .w(px(ANCHO_HEROE))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .justify_between()
            .py(px(32.0))
            .px(px(24.0))
            .bg(linear_gradient(
                165.0,
                linear_color_stop(color(vice::SURFACE2), 0.0),
                linear_color_stop(color(vice::SIDEBAR), 1.0),
            ))
            .border_r_1()
            .border_color(color_a(vice::TEXT, 0.06))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .font_family("Rubik")
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(34.0))
                            .line_height(px(40.0))
                            .child("Axolot"),
                    )
                    .child(
                        div()
                            .text_center()
                            .text_size(px(13.0))
                            .line_height(px(18.0))
                            .text_color(color(vice::TEXT_SECONDARY))
                            .child(t!("setup.tagline")),
                    ),
            )
            .child(
                div()
                    .relative()
                    .size(px(224.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .absolute()
                            .top(px(12.0))
                            .left(px(12.0))
                            .size(px(200.0))
                            .rounded_full()
                            .bg(color_a(vice::ACCENT, 0.14)),
                    )
                    .when_some(self.img.ajolote.clone(), |d, i| {
                        d.child(img(i).w(px(190.0)).h(px(210.0)))
                    }),
            )
            .child(
                div()
                    .px(px(10.0))
                    .py(px(3.0))
                    .rounded_full()
                    .bg(color_a(vice::TEXT, 0.06))
                    .border_1()
                    .border_color(color_a(vice::TEXT, 0.12))
                    .text_size(px(12.0))
                    .text_color(color(vice::TEXT_SECONDARY))
                    .child(format!("v{VERSION}")),
            )
    }

    fn boton(
        &self,
        id: &'static str,
        texto: impl Into<SharedString>,
        estilo: Estilo,
        principal: bool,
        apagado: bool,
        icono: Option<Arc<Image>>,
    ) -> Stateful<Div> {
        let (fondo, letra, encima) = match estilo {
            Estilo::Principal => (vice::ACCENT, vice::ACCENT_TEXT, vice::ACCENT_SOFT),
            Estilo::Secundario => (vice::SURFACE, vice::TEXT, vice::SURFACE2),
            Estilo::Peligro => (vice::DANGER, vice::ACCENT_TEXT, 0xFF7C89),
        };
        let b = div()
            .id(id)
            .h(px(40.0))
            .px(px(18.0))
            .min_w(px(112.0))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .rounded(px(10.0))
            .border_2()
            .border_color(if estilo == Estilo::Secundario {
                color(vice::SURFACE2)
            } else {
                color(fondo)
            })
            .bg(color(fondo))
            .text_color(color(letra))
            .font_weight(FontWeight::SEMIBOLD)
            .whitespace_nowrap()
            .when_some(icono, |d, i| d.child(img(i).size(px(16.0))))
            .child(texto.into());
        if apagado {
            return b.opacity(0.4);
        }
        b.cursor_pointer()
            .when(principal, |d| d.track_focus(&self.foco))
            .tab_index(0)
            .hover(move |s| s.bg(color(encima)))
            .focus(|s| s.border_color(color(vice::TEXT)))
    }

    fn cabeza(&self, c: Cabeza) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .when_some(c.simbolo, |d, i| {
                d.child(img(i).size(px(44.0)).mb(px(4.0)))
            })
            .child(
                div()
                    .font_family("Rubik")
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(24.0))
                    .line_height(px(30.0))
                    .child(c.titulo),
            )
            .when_some(c.texto, |d, t| {
                d.child(
                    div()
                        .text_size(px(14.0))
                        .line_height(px(20.0))
                        .text_color(color(vice::TEXT_SECONDARY))
                        .child(t),
                )
            })
    }

    fn etiqueta(texto: &str) -> Div {
        div()
            .text_size(px(12.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(color(vice::TEXT_SECONDARY))
            .child(texto.to_uppercase())
    }

    fn nota(&self, tono: u32, icono: Option<Arc<Image>>, texto: impl Into<SharedString>) -> Div {
        div()
            .flex()
            .gap(px(10.0))
            .items_start()
            .px(px(12.0))
            .py(px(10.0))
            .rounded(px(10.0))
            .bg(color_a(tono, 0.10))
            .border_1()
            .border_color(color_a(tono, 0.35))
            .text_size(px(13.0))
            .line_height(px(18.0))
            .when_some(icono, |d, i| d.child(img(i).size(px(16.0)).mt(px(1.0)).flex_none()))
            .child(div().flex_1().min_w_0().child(texto.into()))
    }

    fn casilla(
        &self,
        id: &'static str,
        marcada: bool,
        texto: &str,
        nota: Option<&str>,
        cx: &mut Context<Self>,
        al_pulsar: impl Fn(&mut Vista) + 'static,
    ) -> impl IntoElement {
        let caja = div()
            .size(px(18.0))
            .mt(px(1.0))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(5.0))
            .border_2()
            .border_color(color(if marcada {
                vice::ACCENT
            } else {
                vice::TEXT_DISABLED
            }))
            .when(marcada, |d| d.bg(color(vice::ACCENT)))
            .when_some(self.img.marca.clone().filter(|_| marcada), |d, i| {
                d.child(img(i).size(px(12.0)))
            });
        div()
            .id(id)
            .flex()
            .gap(px(10.0))
            .items_start()
            .px(px(8.0))
            .py(px(6.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(gpui::transparent_black())
            .cursor_pointer()
            .tab_index(0)
            .hover(|s| s.bg(color(vice::SURFACE)))
            .focus(|s| s.border_color(color(vice::TEXT)))
            .on_click(cx.listener(move |v, _, _, cx| {
                al_pulsar(v);
                cx.notify();
            }))
            .child(caja)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .flex_1()
                    .min_w_0()
                    .child(texto.to_owned())
                    .when_some(nota, |d, n| {
                        d.child(
                            div()
                                .text_size(px(12.0))
                                .line_height(px(16.0))
                                .text_color(color(vice::TEXT_SECONDARY))
                                .child(n.to_owned()),
                        )
                    }),
            )
    }

    /// Una opción de para quién. Con `fija` (una actualización: va en el mismo modo) es la única
    /// que se muestra, sin poder tocarla, y `fija` dice por qué.
    fn tarjeta_alcance(
        &self,
        a: Alcance,
        fija: Option<&'static str>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let fijo = fija.is_some();
        let elegida = self.alcance == a;
        // Cortas (título y una línea), así se ven todas las opciones sin desplazar. Con `fija`
        // va sola, a todo el ancho, con el porqué.
        let (id, titulo, nota) = match a {
            Alcance::Usuario => ("alcance-yo", t!("setup.scope_me"), t!("setup.scope_me_short_note")),
            Alcance::Todos => (
                "alcance-todos",
                if fijo { t!("setup.scope_all") } else { t!("setup.scope_all_short") },
                t!("setup.scope_all_short_note"),
            ),
        };
        let nota = fija.unwrap_or(nota);
        let radio = div()
            .size(px(18.0))
            .mt(px(1.0))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_2()
            .border_color(color(if elegida {
                vice::ACCENT
            } else {
                vice::TEXT_DISABLED
            }))
            .when(elegida, |d| {
                d.child(div().size(px(8.0)).rounded_full().bg(color(vice::ACCENT)))
            });
        div()
            .id(id)
            .flex_1()
            .min_w_0()
            .flex()
            .gap(px(10.0))
            .items_start()
            .p(px(12.0))
            .rounded(px(12.0))
            .border_2()
            .border_color(color(if elegida {
                vice::ACCENT
            } else {
                vice::SURFACE2
            }))
            .bg(if elegida {
                color_a(vice::ACCENT, 0.10)
            } else {
                color(vice::SURFACE)
            })
            .child(radio)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .flex()
                            .items_start()
                            .gap(px(6.0))
                            .child(div().flex_1().min_w_0().child(titulo))
                            .when(a == Alcance::Todos && !sistema::elevado(), |d| {
                                d.when_some(self.img.escudo_gris.clone(), |d, i| {
                                    d.child(img(i).size(px(14.0)).mt(px(3.0)).flex_none())
                                })
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .line_height(px(16.0))
                            .text_color(color(vice::TEXT_SECONDARY))
                            .child(nota),
                    ),
            )
            .when(!fijo, |d| {
                d.cursor_pointer()
                    .tab_index(0)
                    .hover(|s| s.border_color(color(vice::ACCENT_SOFT)))
                    .focus(|s| s.border_color(color(vice::TEXT)))
                    .on_click(cx.listener(move |v, _, _, cx| v.elegir_alcance(a, cx)))
            })
    }

    fn elegir(&self, cx: &mut Context<Self>) -> (Cabeza, Vec<AnyElement>, Vec<AnyElement>) {
        let Some(plan) = self.plan() else {
            return (
                Cabeza {
                    simbolo: None,
                    titulo: "".into(),
                    texto: None,
                },
                vec![],
                vec![],
            );
        };
        let actualizar = plan.anterior.is_some();
        let cabeza = Cabeza {
            simbolo: None,
            titulo: if actualizar {
                t!("setup.update_heading").into()
            } else {
                t!("setup.install_heading").into()
            },
            texto: plan
                .anterior
                .as_ref()
                .map(|v| t!("setup.update_body", old = v, new = VERSION).into()),
        };
        // Lo que hay que saber antes de seguir va arriba, donde se ve.
        let mut cuerpo: Vec<AnyElement> = Vec::new();
        if let Some(a) = self.aviso {
            cuerpo.push(
                self.nota(vice::WARN, self.img.aviso_chico.clone(), a)
                    .into_any_element(),
            );
        }
        if plan.abierto {
            cuerpo.push(
                self.nota(vice::WARN, self.img.aviso_chico.clone(), t!("setup.running_note"))
                    .into_any_element(),
            );
        }
        if plan.msi.is_some() {
            cuerpo.push(
                self.nota(vice::INFO, self.img.info.clone(), t!("setup.msi_note"))
                    .into_any_element(),
            );
        }
        // Para quién.
        let tarjetas = if plan.alcance_fijo {
            let por_que = match plan.alcance {
                Alcance::Usuario => t!("msi.installed_for_me"),
                Alcance::Todos => t!("msi.installed_for_all"),
            };
            div()
                .flex()
                .child(self.tarjeta_alcance(plan.alcance, Some(por_que), cx))
        } else {
            div()
                .flex()
                .gap(px(10.0))
                .child(self.tarjeta_alcance(Alcance::Usuario, None, cx))
                .child(self.tarjeta_alcance(Alcance::Todos, None, cx))
        };
        cuerpo.push(
            div()
                .track_focus(&self.secciones[0])
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(Self::etiqueta(t!("setup.scope_heading")))
                .child(tarjetas)
                .into_any_element(),
        );
        // Dónde.
        let carpeta = div()
            .track_focus(&self.secciones[1])
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(Self::etiqueta(t!("setup.folder_label")))
            .child(
                div()
                    .flex()
                    .gap(px(10.0))
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h(px(40.0))
                            .px(px(12.0))
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .rounded(px(10.0))
                            .bg(color(vice::SURFACE))
                            .border_1()
                            .border_color(color(vice::SURFACE2))
                            .when_some(self.img.carpeta.clone(), |d, i| {
                                d.child(img(i).size(px(16.0)).flex_none())
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(13.0))
                                    .child(self.destino.display().to_string()),
                            ),
                    )
                    .when(!plan.destino_fijo, |d| {
                        d.child(
                            self.boton(
                                "cambiar",
                                t!("setup.change_folder"),
                                Estilo::Secundario,
                                false,
                                false,
                                None,
                            )
                            .on_click(cx.listener(|v, _, window, cx| v.cambiar_carpeta(window, cx))),
                        )
                    }),
            );
        cuerpo.push(carpeta.into_any_element());
        // Opciones.
        let mut opciones = div()
            .track_focus(&self.secciones[2])
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(div().mb(px(6.0)).child(Self::etiqueta(t!("setup.options_heading"))))
            .child(self.casilla(
                "escritorio",
                self.escritorio,
                t!("setup.desktop"),
                None,
                cx,
                |v| v.escritorio = !v.escritorio,
            ));
        // Solo lo instalado para tu usuario se actualiza sin pedir permiso.
        if self.alcance == Alcance::Usuario {
            opciones = opciones.child(self.casilla(
                "actualizar-solo",
                self.actualizar_solo,
                t!("setup.auto_update"),
                Some(t!("setup.auto_update_note")),
                cx,
                |v| v.actualizar_solo = !v.actualizar_solo,
            ));
        }
        if !self.hay_obs {
            opciones = opciones.child(self.casilla(
                "obs",
                self.con_obs,
                t!("setup.obs_toggle"),
                Some(t!("setup.install_with_obs_note")),
                cx,
                |v| v.con_obs = !v.con_obs,
            ));
        }
        cuerpo.push(opciones.into_any_element());
        let pide_permiso = self.alcance == Alcance::Todos && !sistema::elevado();
        let pie = vec![
            self.boton(
                "cancelar",
                t!("common.cancel"),
                Estilo::Secundario,
                false,
                false,
                None,
            )
            .on_click(cx.listener(|v, _, _, cx| v.cerrar(1, cx)))
            .into_any_element(),
            self.boton(
                "instalar",
                if actualizar {
                    t!("setup.update")
                } else {
                    t!("setup.install")
                },
                Estilo::Principal,
                true,
                false,
                pide_permiso.then(|| self.img.escudo.clone()).flatten(),
            )
            .on_click(cx.listener(|v, _, window, cx| v.instalar(window, cx)))
            .into_any_element(),
        ];
        (cabeza, cuerpo, pie)
    }

    /// Si lo de en medio no entra: una barra a la derecha (en el margen) y abajo un degradado
    /// que dice que sigue. Se dibuja después del cuerpo, con lo que ya midió en este cuadro.
    fn desplazamiento(&self) -> impl IntoElement {
        let h = self.desplazar.clone();
        canvas(
            |_, _, _| {},
            move |area, (), window, _| {
                let max = h.max_offset().height;
                if max <= px(1.0) {
                    return;
                }
                let alto = area.size.height;
                let bajado = (-h.offset().y).clamp(px(0.0), max);
                if bajado < max - px(1.0) {
                    let fundido = Bounds::new(
                        point(area.origin.x, area.origin.y + alto - px(28.0)),
                        size(area.size.width - px(16.0), px(28.0)),
                    );
                    window.paint_quad(fill(
                        fundido,
                        linear_gradient(
                            180.0,
                            linear_color_stop(color_a(vice::BG, 0.0), 0.0),
                            linear_color_stop(color(vice::BG), 1.0),
                        ),
                    ));
                }
                let pulgar = (alto * (alto / (alto + max))).max(px(28.0));
                let arriba = area.origin.y + (alto - pulgar) * (bajado / max);
                let barra = Bounds::new(
                    point(area.origin.x + area.size.width - px(9.0), arriba),
                    size(px(4.0), pulgar),
                );
                window.paint_quad(fill(barra, color_a(vice::TEXT, 0.28)).corner_radii(px(2.0)));
            },
        )
        .absolute()
        .top_0()
        .bottom_0()
        .left_0()
        // El margen derecho (32 px) es de la barra.
        .right(px(-20.0))
    }

    fn barra(&self, fraccion: Option<f32>) -> impl IntoElement {
        let relleno = linear_gradient(
            90.0,
            linear_color_stop(color(vice::ACCENT), 0.0),
            linear_color_stop(color(vice::ACCENT_SOFT), 1.0),
        );
        let dentro = match fraccion {
            Some(f) => div()
                .absolute()
                .top_0()
                .left_0()
                .h_full()
                .w(relative(f.clamp(0.0, 1.0)))
                .rounded_full()
                .bg(relleno),
            None => {
                // Sin porcentaje: un tramo que va y viene.
                let t = self.empezo.elapsed().as_secs_f32() % 1.6 / 1.6;
                div()
                    .absolute()
                    .top_0()
                    .h_full()
                    .w(relative(0.3))
                    .left(relative(t * 1.3 - 0.3))
                    .rounded_full()
                    .bg(relleno)
            }
        };
        div()
            .relative()
            .w_full()
            .h(px(10.0))
            .rounded_full()
            .bg(color(vice::SURFACE2))
            .overflow_hidden()
            .child(dentro)
    }

    fn trabajando(&self, avance: Option<&Avance>, texto: &str) -> Vec<AnyElement> {
        let fraccion = avance.map(|a| a.milesimas() as f32 / 1000.0);
        let mut v = vec![
            div()
                .flex()
                .justify_between()
                .text_size(px(13.0))
                .child(texto.to_owned())
                .when_some(fraccion, |d, f| {
                    d.child(
                        div()
                            .text_color(color(vice::TEXT_SECONDARY))
                            .child(format!("{}%", (f * 100.0).round() as u32)),
                    )
                })
                .into_any_element(),
            self.barra(fraccion).into_any_element(),
        ];
        if avance.is_some_and(|a| a.esperando_permiso()) {
            v.push(
                self.nota(
                    vice::INFO,
                    self.img.escudo_info.clone(),
                    t!("setup.waiting_permission"),
                )
                .into_any_element(),
            );
        }
        v
    }

    fn listo(&self, cx: &mut Context<Self>) -> (Cabeza, Vec<AnyElement>, Vec<AnyElement>) {
        let sin_accesos = matches!(self.modo, Modo::Instalar { sin_accesos: true, .. });
        let mut texto = if self.escritorio && !sin_accesos {
            t!("setup.done_body_desktop").to_owned()
        } else {
            t!("setup.done_body").to_owned()
        };
        if self.obs_listo {
            texto.push_str("\n\n");
            texto.push_str(t!("setup.obs_done"));
        }
        let mut cuerpo = Vec::new();
        if self.en_uso {
            cuerpo.push(
                self.nota(vice::WARN, self.img.aviso_chico.clone(), t!("setup.was_open"))
                    .into_any_element(),
            );
        }
        let mut pie = vec![
            self.boton(
                "cerrar",
                t!("setup.close"),
                Estilo::Secundario,
                self.en_uso,
                false,
                None,
            )
            .on_click(cx.listener(|v, _, _, cx| v.cerrar(0, cx)))
            .into_any_element(),
        ];
        if !self.en_uso {
            pie.push(
                self.boton("abrir", t!("setup.open"), Estilo::Principal, true, false, None)
                    .on_click(cx.listener(|v, _, _, cx| v.abrir(cx)))
                    .into_any_element(),
            );
        }
        (
            Cabeza {
                simbolo: self.img.listo.clone(),
                titulo: t!("setup.done_heading").into(),
                texto: Some(texto.into()),
            },
            cuerpo,
            pie,
        )
    }

    fn fallo(
        &self,
        encabezado: &'static str,
        detalle: &str,
        copiado: bool,
        cx: &mut Context<Self>,
    ) -> (Cabeza, Vec<AnyElement>, Vec<AnyElement>) {
        let cuerpo = vec![
            div()
                .p(px(12.0))
                .rounded(px(10.0))
                .bg(color(vice::SURFACE))
                .border_1()
                .border_color(color(vice::SURFACE2))
                .font_family("Consolas")
                .text_size(px(12.0))
                .line_height(px(17.0))
                .text_color(color(vice::TEXT_SECONDARY))
                .child(detalle.to_owned())
                .into_any_element(),
        ];
        let pie = vec![
            self.boton(
                "copiar",
                if copiado {
                    t!("setup.copied")
                } else {
                    t!("setup.copy_detail")
                },
                Estilo::Secundario,
                false,
                false,
                None,
            )
            .on_click(cx.listener(|v, _, _, cx| v.copiar(cx)))
            .into_any_element(),
            self.boton("cerrar", t!("setup.close"), Estilo::Principal, true, false, None)
                .on_click(cx.listener(|v, _, _, cx| v.cerrar(1, cx)))
                .into_any_element(),
        ];
        (
            Cabeza {
                simbolo: self.img.error.clone(),
                titulo: encabezado.into(),
                texto: None,
            },
            cuerpo,
            pie,
        )
    }

    fn pantalla(&self, cx: &mut Context<Self>) -> (Cabeza, Vec<AnyElement>, Vec<AnyElement>) {
        match &self.pantalla {
            Pantalla::Elegir => self.elegir(cx),
            Pantalla::Instalando { avance } => (
                Cabeza {
                    simbolo: None,
                    titulo: t!("setup.installing_heading").into(),
                    texto: Some(
                        t!(
                            "setup.installing_body",
                            folder = self.destino.display().to_string()
                        )
                        .into(),
                    ),
                },
                self.trabajando(Some(avance), avance.paso().texto()),
                vec![],
            ),
            Pantalla::InstalandoObs => (
                Cabeza {
                    simbolo: None,
                    titulo: t!("setup.installing_obs_heading").into(),
                    texto: Some(t!("setup.installing_obs_body").into()),
                },
                self.trabajando(None, ""),
                vec![],
            ),
            Pantalla::ObsFallo { detalle } => (
                Cabeza {
                    simbolo: self.img.aviso.clone(),
                    titulo: t!("setup.obs_failed_heading").into(),
                    texto: Some(t!("setup.obs_failed_body", detail = detalle).into()),
                },
                vec![],
                vec![
                    self.boton(
                        "descarga",
                        t!("setup.obs_download"),
                        Estilo::Secundario,
                        false,
                        false,
                        None,
                    )
                    .on_click(cx.listener(|_, _, _, _| obs::abrir_descarga()))
                    .into_any_element(),
                    self.boton("seguir", t!("setup.obs_skip"), Estilo::Principal, true, false, None)
                        .on_click(cx.listener(|v, _, _, cx| v.ir(Pantalla::Listo, cx)))
                        .into_any_element(),
                ],
            ),
            Pantalla::Listo => self.listo(cx),
            Pantalla::Fallo {
                encabezado,
                detalle,
                copiado,
            } => self.fallo(encabezado, detalle, *copiado, cx),
            Pantalla::Desinstalar => {
                let para_usuario = self.alcance == Alcance::Usuario;
                let mut cuerpo = Vec::new();
                if para_usuario {
                    cuerpo.push(
                        self.casilla(
                            "borrar-datos",
                            self.borrar_datos,
                            t!("setup.delete_data"),
                            None,
                            cx,
                            |v| v.borrar_datos = !v.borrar_datos,
                        )
                        .into_any_element(),
                    );
                }
                if self.abierto {
                    cuerpo.push(
                        self.nota(
                            vice::WARN,
                            self.img.aviso_chico.clone(),
                            t!("setup.uninstall_wait"),
                        )
                        .into_any_element(),
                    );
                }
                let pie = vec![
                    self.boton(
                        "cancelar",
                        t!("common.cancel"),
                        Estilo::Secundario,
                        self.abierto,
                        false,
                        None,
                    )
                    .on_click(cx.listener(|v, _, _, cx| v.cerrar(1, cx)))
                    .into_any_element(),
                    self.boton(
                        "desinstalar",
                        t!("setup.uninstall"),
                        Estilo::Peligro,
                        !self.abierto,
                        self.abierto,
                        None,
                    )
                    .when(!self.abierto, |b| {
                        b.on_click(cx.listener(|v, _, window, cx| v.desinstalar(window, cx)))
                    })
                    .into_any_element(),
                ];
                (
                    Cabeza {
                        simbolo: None,
                        titulo: t!("setup.uninstall_heading").into(),
                        texto: Some(
                            t!(
                                "setup.uninstall_body",
                                folder = self.destino.display().to_string()
                            )
                            .into(),
                        ),
                    },
                    cuerpo,
                    pie,
                )
            }
            Pantalla::Desinstalando => (
                Cabeza {
                    simbolo: None,
                    titulo: t!("setup.uninstalling_heading").into(),
                    texto: None,
                },
                self.trabajando(None, ""),
                vec![],
            ),
            Pantalla::Desinstalado { texto } => (
                Cabeza {
                    simbolo: self.img.listo.clone(),
                    titulo: t!("setup.uninstalled_heading").into(),
                    texto: Some(texto.clone().into()),
                },
                vec![],
                vec![
                    self.boton("cerrar", t!("setup.close"), Estilo::Principal, true, false, None)
                        .on_click(cx.listener(|v, _, _, cx| v.cerrar(0, cx)))
                        .into_any_element(),
                ],
            ),
        }
    }
}

impl Render for Vista {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.enfocar) {
            window.focus(&self.foco);
        }
        let (cabeza, cuerpo, pie) = self.pantalla(cx);
        let sin_pie = pie.is_empty();
        div()
            .size_full()
            .flex()
            .bg(color(vice::BG))
            .text_color(color(vice::TEXT))
            .font_family("Inter")
            .text_size(px(14.0))
            .line_height(px(20.0))
            .on_key_down(cx.listener(Self::tecla))
            .child(self.heroe())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .gap(px(18.0))
                    .px(px(32.0))
                    .pt(px(30.0))
                    .pb(px(24.0))
                    .child(self.cabeza(cabeza))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .id("cuerpo")
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .track_scroll(&self.desplazar)
                                    .flex()
                                    .flex_col()
                                    .gap(px(16.0))
                                    .children(cuerpo),
                            )
                            .child(self.desplazamiento()),
                    )
                    .when(!sin_pie, |d| {
                        d.child(div().flex().justify_end().gap(px(10.0)).children(pie))
                    }),
            )
    }
}

/// Espera en segundo plano el resultado de un trabajo (que corre en su hilo) y redibuja mientras
/// tanto (la barra de avance). Al terminar llama a `listo`.
fn esperar<T: 'static>(
    window: &mut Window,
    cx: &mut Context<Vista>,
    rx: mpsc::Receiver<T>,
    listo: impl FnOnce(&mut Vista, T, &mut Window, &mut Context<Vista>) + 'static,
) {
    cx.spawn_in(window, async move |this: WeakEntity<Vista>, cx: &mut AsyncWindowContext| {
        let resultado = loop {
            cx.background_executor()
                .timer(Duration::from_millis(60))
                .await;
            match rx.try_recv() {
                Ok(r) => break Some(r),
                Err(TryRecvError::Empty) => {
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        return;
                    }
                }
                Err(TryRecvError::Disconnected) => break None,
            }
        };
        let _ = this.update_in(cx, |v, window, cx| match resultado {
            Some(r) => listo(v, r, window, cx),
            None => {
                // El hilo se cayó (no debería): se dice en vez de quedar esperando.
                v.ocupado.set(false);
                v.ir(
                    Pantalla::Fallo {
                        encabezado: t!("setup.failed_heading"),
                        detalle: "the installer stopped unexpectedly".into(),
                        copiado: false,
                    },
                    cx,
                );
            }
        });
    })
    .detach();
}

/// La carpeta elegida, con `Axolot` al final si no lo tiene (así no se llena `D:\` de archivos).
fn con_nombre(elegida: &Path) -> PathBuf {
    let nombre = &sistema::nombres().carpeta;
    let ya = elegida
        .file_name()
        .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(nombre));
    if ya {
        elegida.to_path_buf()
    } else {
        elegida.join(nombre)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_carpeta_elegida_lleva_el_nombre() {
        // En las pruebas el nombre es el de prueba (ver sistema::nombres).
        let n = &sistema::nombres().carpeta;
        assert_eq!(con_nombre(Path::new(r"D:\Apps")), Path::new(r"D:\Apps").join(n));
        let ya = Path::new(r"D:\Apps").join(n.to_uppercase());
        assert_eq!(con_nombre(&ya), ya);
    }

    #[test]
    fn las_imagenes_se_dibujan() {
        let i = Imagenes::new();
        for (nombre, img) in [
            ("ajolote", &i.ajolote),
            ("escudo", &i.escudo),
            ("marca", &i.marca),
            ("listo", &i.listo),
            ("error", &i.error),
            ("aviso", &i.aviso),
            ("carpeta", &i.carpeta),
        ] {
            assert!(img.is_some(), "{nombre}");
        }
    }
}
