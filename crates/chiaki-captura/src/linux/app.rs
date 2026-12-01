// SPDX-License-Identifier: AGPL-3.0-only
// Extra: Axolot en Linux.
//! La ventana del visor de la capturadora en Linux.
//!
//! Es un proceso aparte, como en Windows (`axolot --capturadora`), con una sola ventana de
//! gpui: el video se pinta con `paint_surface` (NV12 a la GPU, ver `docs/VIDEO-GPU-LINUX.md`) y
//! encima van los avisos, las estadísticas y el menú rápido, como elementos normales de gpui.
//!
//! La ventana se repinta en cada refresco de pantalla (`request_animation_frame`) y siempre con
//! el fotograma más nuevo: el hilo de video no hace cola.
//!
//! El menú (Tab) usa la misma lógica que en Windows ([`crate::menu`]): mismas filas, mismas
//! teclas, no se cierra al elegir y tiene su botón de cerrar. Solo salen las filas que
//! funcionan en Linux.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use chiaki_i18n::t;
use chiaki_plus::grabacion::{self, Grabacion};
use gpui::{
    App, Application, Bounds, Context, Element, ElementId, FocusHandle, GlobalElementId,
    InspectorElementId, IntoElement, KeyDownEvent, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, Pixels, Point, Render, Size, Style, TitlebarOptions, Window, WindowBounds,
    WindowOptions, canvas, div, prelude::*, px, relative, rgb, rgba, size,
};

use super::Compartido;
use crate::formato::{self, Matriz, Rango};
use crate::menu::{self, Accion, Fila, Menu, TeclaMenu};
use crate::{EstadoVideo, bloquear};

/// Opciones de la línea de órdenes (`axolot --capturadora …`).
#[derive(Clone, Debug, Default)]
pub struct Opciones {
    /// Cerrar solo tras N segundos (para pruebas).
    pub segundos: Option<u64>,
    /// Empezar en ventana en vez de a pantalla completa.
    pub ventana: bool,
    /// Ruta (`/dev/video2`) o parte del nombre de la capturadora si hay varias.
    pub dispositivo: Option<String>,
    /// Entrada de audio a usar (parte de su nombre en ALSA) en vez de la de la capturadora.
    pub audio: Option<String>,
    /// No abrir OBS ni ofrecer clips y grabación (para pruebas).
    pub sin_obs: bool,
}

/// Lo que pasó en la sesión, para el log.
#[derive(Clone, Debug, Default)]
pub struct Informe {
    pub mostrados: u64,
    pub capturados: u64,
    pub segundos: f64,
    pub modo: Option<String>,
}

impl Informe {
    pub fn resumen(&self) -> String {
        format!(
            "{} frames shown, {} captured in {:.1} s ({})",
            self.mostrados,
            self.capturados,
            self.segundos,
            self.modo.as_deref().unwrap_or("no capture card")
        )
    }
}

/// Abre el visor y no vuelve hasta que se cierra.
pub fn correr(op: Opciones) -> Result<Informe, String> {
    let comp = Arc::new(Compartido::nuevo());
    let inicio = Instant::now();
    // Extra: la sesión de la capturadora en el historial (de qué consola es cada clip).
    let sesion_historial = chiaki_plus::sesiones::empezar(chiaki_plus::sesiones::ID_CAPTURA);

    let video = {
        let comp = Arc::clone(&comp);
        let dispositivo = op.dispositivo.clone();
        std::thread::Builder::new()
            .name("captura-video".into())
            .spawn(move || super::hilo_video(&comp, dispositivo.as_deref()))
            .map_err(|e| e.to_string())?
    };
    let audio = {
        let comp = Arc::clone(&comp);
        let preferida = op.audio.clone();
        std::thread::Builder::new()
            .name("captura-audio".into())
            .spawn(move || super::audio::hilo_audio(&comp, preferida.as_deref()))
            .map_err(|e| e.to_string())?
    };

    // Grabación de la partida y clips (F9) con OBS, como en Windows y en Remote Play. Sin OBS
    // instalado el visor funciona igual, sin esas filas activas.
    let grabar: Option<&'static Grabacion> =
        (!op.sin_obs && chiaki_plus::obs::instalado()).then(|| {
            let config = chiaki_settings::Settings::open(None)
                .ok()
                .as_ref()
                .map(grabacion::config_de)
                .unwrap_or_default();
            // Vive lo que el proceso, como en Windows.
            let g: &'static Grabacion = Box::leak(Box::new(Grabacion::con_escena(
                chiaki_plus::obs::ESCENA_CAPTURADORA,
            )));
            g.sesion_iniciada(config);
            g
        });

    let informe = Arc::new(std::sync::Mutex::new(Informe::default()));
    {
        let comp = Arc::clone(&comp);
        let informe = Arc::clone(&informe);
        let op = op.clone();
        Application::new().run(move |cx: &mut App| {
            let limites = Bounds::centered(None, size(px(1280.0), px(720.0)), cx);
            let abierta = cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(limites)),
                    titlebar: Some(TitlebarOptions {
                        title: Some(format!("Axolot · {}", t!("capture.discord.modo")).into()),
                        ..Default::default()
                    }),
                    window_min_size: Some(size(px(640.0), px(360.0))),
                    app_id: Some("io.github.Josue2727.Axolot".to_owned()),
                    ..Default::default()
                },
                |window, cx| {
                    if !op.ventana {
                        window.toggle_fullscreen();
                    }
                    let visor = cx.new(|cx| Visor::nuevo(comp, informe, op, grabar, cx));
                    let foco = visor.read(cx).foco.clone();
                    window.focus(&foco);
                    visor
                },
            );
            if let Err(e) = abierta {
                tracing::error!("capture: could not open the window: {e}");
                cx.quit();
            }
            // Una sola ventana: al cerrarla termina el visor.
            cx.on_window_closed(|cx| cx.quit()).detach();
        });
    }

    comp.parar.store(true, Ordering::Relaxed);
    let _ = video.join();
    let _ = audio.join();
    if let Some(g) = grabar {
        g.sesion_terminada();
        g.salir(Duration::from_secs(6));
    }
    if let Some(inicio) = sesion_historial {
        chiaki_plus::sesiones::terminar(chiaki_plus::sesiones::ID_CAPTURA, inicio);
    }
    let mut informe = bloquear(&informe).clone();
    informe.capturados = comp.capturados.load(Ordering::Relaxed);
    informe.segundos = inicio.elapsed().as_secs_f64();
    Ok(informe)
}

/// Combinaciones de matriz y rango entre las que se cambia con F2 (las mismas que en Windows).
fn color_de(indice: usize) -> (Matriz, Rango) {
    formato::COLORES[indice % formato::COLORES.len()]
}

/// El color con el que se empieza según el formato: el MJPEG es JPEG (BT.601 de rango completo);
/// lo demás es video (BT.709 de rango limitado, lo que manda la PS5 por HDMI).
fn color_inicial(sub: formato::Sub) -> usize {
    let buscado = match sub {
        formato::Sub::Mjpg => (Matriz::Bt601, Rango::Completo),
        _ => (Matriz::Bt709, Rango::Limitado),
    };
    formato::COLORES
        .iter()
        .position(|c| *c == buscado)
        .unwrap_or(0)
}

/// Niveles de nitidez AMD FidelityFX CAS (F5), como en Windows: clave del nombre y fuerza para
/// el sombreador (0 = apagada; «suave» es la fuerza mínima, que en el sombreador tiene que ser
/// mayor que cero para que se active).
const NITIDEZ: [(&str, f32); 4] = [
    ("capture.nitidez.apagada", 0.0),
    ("capture.nitidez.suave", 0.01),
    ("capture.nitidez.media", 0.5),
    ("capture.nitidez.fuerte", 1.0),
];
/// Nivel con el que empieza: se nota sin exagerar.
const NITIDEZ_INICIAL: usize = 2;

/// Nuevo nivel de nitidez tras una acción del menú o del teclado.
fn nivel_nitidez(actual: usize, accion: Accion) -> usize {
    let ultimo = NITIDEZ.len() - 1;
    match accion {
        Accion::NitidezMas => (actual + 1).min(ultimo),
        Accion::NitidezMenos => actual.saturating_sub(1),
        Accion::NitidezNivel(n) => usize::from(n).min(ultimo),
        _ => (actual + 1) % (ultimo + 1),
    }
}

/// La conversión de color para el sombreador: de la matriz y el rango de [`crate::formato`] a
/// los uniformes de `gpui::SurfaceColor` (ver `shaders.wgsl`).
fn color_para_gpu(m: Matriz, r: Rango, nitidez: f32) -> gpui::SurfaceColor {
    let (kr, kb) = match m {
        Matriz::Bt601 => (0.299_f32, 0.114_f32),
        Matriz::Bt709 => (0.2126, 0.0722),
    };
    let kg = 1.0 - kr - kb;
    let (y_desde, y_escala, c_escala) = match r {
        Rango::Limitado => (16.0 / 255.0, 255.0 / 219.0, 255.0 / 224.0),
        Rango::Completo => (0.0, 1.0, 1.0),
    };
    gpui::SurfaceColor {
        range: [y_desde, y_escala, c_escala, 128.0 / 255.0],
        matrix: [
            2.0 * (1.0 - kr),
            2.0 * (1.0 - kb) * kb / kg,
            2.0 * (1.0 - kr) * kr / kg,
            2.0 * (1.0 - kb),
        ],
        extra: [0.0, nitidez, kr, kb],
        adjust: [0.0, 1.0, 1.0, 1.0],
        grade: [1.0, 0.0, 0.0, 0.0],
    }
}

/// Sube o baja el volumen un 5 %, entre 0 y 100 (el mismo paso que en Windows).
fn cambiar_volumen(actual: u32, subir: bool) -> u32 {
    if subir {
        (actual + 5).min(100)
    } else {
        actual.saturating_sub(5)
    }
}

/// Las filas del menú que funcionan en Linux. Lo demás es de Windows por ahora: la captura de
/// pantalla, el modo streamer, el mando del PC hacia la PS5, la fluidez AMD y RTX Video.
fn disponible(a: Accion) -> bool {
    matches!(
        a,
        Accion::Clip
            | Accion::ClipDe(_)
            | Accion::Grabar
            | Accion::Directo
            | Accion::Grabaciones
            | Accion::Colores
            | Accion::Nitidez
            | Accion::Sonido
            | Accion::Estadisticas
            | Accion::PantallaCompleta
            | Accion::Salir
            | Accion::Mas
            | Accion::Volver
    )
}

/// Tecla de gpui → tecla del menú (las mismas que en Windows).
fn tecla_de_menu(tecla: &str) -> Option<TeclaMenu> {
    Some(match tecla {
        "up" => TeclaMenu::Arriba,
        "down" => TeclaMenu::Abajo,
        "left" => TeclaMenu::Izquierda,
        "right" => TeclaMenu::Derecha,
        "enter" | "space" => TeclaMenu::Aceptar,
        "escape" | "backspace" => TeclaMenu::Cerrar,
        "tab" => TeclaMenu::Alternar,
        _ => return None,
    })
}

/// Tecla de gpui → acción del visor (las mismas que en Windows; F3, F6, F7, F8 y F12 son de
/// funciones que en Linux todavía no están).
fn accion_de_tecla(tecla: &str, ctrl: bool, alt: bool, completa: bool) -> Option<Accion> {
    Some(match tecla {
        "f9" => Accion::Clip,
        "f4" => Accion::Estadisticas,
        "f5" => Accion::Nitidez,
        "+" | "=" => Accion::VolumenMas,
        "-" => Accion::VolumenMenos,
        "f11" => Accion::PantallaCompleta,
        "enter" if alt => Accion::PantallaCompleta,
        "escape" if completa => Accion::QuitarPantallaCompleta,
        "f2" => Accion::Colores,
        "m" if !ctrl && !alt => Accion::Sonido,
        "f1" => Accion::Ayuda,
        "q" | "w" if ctrl => Accion::Salir,
        _ => return None,
    })
}

/// Tiempo para confirmar «Transmitir en directo» (pulsarlo otra vez).
const CONFIRMAR_DIRECTO: Duration = Duration::from_secs(5);

/// La vista del visor.
pub struct Visor {
    comp: Arc<Compartido>,
    informe: Arc<std::sync::Mutex<Informe>>,
    op: Opciones,
    grabar: Option<&'static Grabacion>,
    pub foco: FocusHandle,
    inicio: Instant,
    menu: Menu,
    /// Índice en [`formato::COLORES`].
    color: usize,
    /// El color lo eligió la persona con F2 (ya no se cambia solo al cambiar de modo).
    color_elegido: bool,
    /// Índice en [`NITIDEZ`].
    nitidez: usize,
    estadisticas: bool,
    confirmar_directo: Option<Instant>,
    /// Aviso pasajero (texto, hasta cuándo).
    aviso: Option<(String, Instant)>,
    /// Para medir los fotogramas por segundo en pantalla y de la capturadora.
    ultimo_id: u64,
    mostrados: u64,
    medida: (Instant, u64, u64),
    fps: (f64, f64),
    /// Extra: la consola que llega por la capturadora (nombre en los avisos y en los clips).
    consola: crate::consola::Consola,
    /// Extra: dónde quedó dibujada la barra del volumen (para el clic y el arrastre).
    barra: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl Visor {
    fn nuevo(
        comp: Arc<Compartido>,
        informe: Arc<std::sync::Mutex<Informe>>,
        op: Opciones,
        grabar: Option<&'static Grabacion>,
        cx: &mut Context<Self>,
    ) -> Self {
        let ahora = Instant::now();
        let consola = crate::consola::Consola::de_ajustes(
            chiaki_settings::Settings::open(None).ok().as_ref(),
            op.dispositivo.as_deref(),
        );
        chiaki_plus::clips::poner_consola(consola.fuente.etiqueta_archivos());
        Visor {
            consola,
            comp,
            informe,
            op,
            grabar,
            foco: cx.focus_handle(),
            inicio: ahora,
            menu: Menu::default(),
            color: 0,
            color_elegido: false,
            nitidez: NITIDEZ_INICIAL,
            estadisticas: false,
            confirmar_directo: None,
            aviso: None,
            ultimo_id: 0,
            mostrados: 0,
            medida: (ahora, 0, 0),
            fps: (0.0, 0.0),
            barra: Rc::default(),
        }
    }

    fn avisar(&mut self, texto: impl Into<String>) {
        self.aviso = Some((texto.into(), Instant::now() + Duration::from_secs(3)));
    }

    /// Lo que muestra el menú rápido.
    fn datos(&self, completa: bool) -> menu::Datos {
        let (m, r) = color_de(self.color);
        let carpeta = self
            .grabar
            .and_then(Grabacion::carpeta)
            .unwrap_or_else(chiaki_plus::carpetas::videos_del_usuario);
        menu::Datos {
            clips: self.grabar.is_some(),
            grabando: self.grabar.and_then(Grabacion::grabando),
            directo: self.grabar.and_then(Grabacion::directo).map(|d| d.texto()),
            confirmar_directo: self.confirmando_directo(),
            carpeta: carpeta
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            streamer: false,
            mando: menu::EstadoMando::Apagado,
            remote_play: false,
            colores: formato::nombre_color(m, r).to_string(),
            nitidez: chiaki_i18n::t(NITIDEZ[self.nitidez].0).to_owned(),
            nitidez_nivel: self.nitidez as u8,
            fluidez: String::new(),
            afmf: None,
            rtx_vsr: String::new(),
            rtx_hdr: String::new(),
            fsr: String::new(),
            xess: false,
            nvidia: false,
            silencio: self.comp.silencio.load(Ordering::Relaxed),
            volumen: self.comp.volumen.load(Ordering::Relaxed),
            estadisticas: self.estadisticas,
            completa,
            // El informe de rendimiento, por ahora solo en el visor de Windows.
            informe: None,
            hdr: String::new(),
        }
    }

    fn confirmando_directo(&self) -> bool {
        self.confirmar_directo
            .is_some_and(|t| t.elapsed() < CONFIRMAR_DIRECTO)
    }

    /// Las filas de la página abierta, sin las que en Linux no hacen nada.
    fn filas(&self, completa: bool) -> Vec<Fila> {
        menu::filas_de(self.menu.pagina, &self.datos(completa))
            .into_iter()
            .filter(|f| disponible(f.accion))
            // Extra: aquí el menú es una lista (la cuadrícula es de la capa de Windows): las
            // flechas van de una fila a otra.
            .map(|f| Fila {
                forma: menu::Forma::Lista,
                ..f
            })
            .collect()
    }

    fn tecla(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let (ctrl, alt) = (k.modifiers.control, k.modifiers.alt);
        let completa = window.is_fullscreen();
        // Con el menú abierto sus teclas mandan; Tab lo abre y lo cierra siempre.
        let del_menu = tecla_de_menu(k.key.as_str())
            .filter(|t| !ctrl && !alt && (self.menu.abierto || *t == TeclaMenu::Alternar));
        if let Some(t) = del_menu {
            let filas = self.filas(completa);
            if let Some(accion) = self.menu.tecla(t, &filas) {
                self.ejecutar(accion, true, window, cx);
            }
        } else if let Some(accion) = accion_de_tecla(k.key.as_str(), ctrl, alt, completa) {
            self.ejecutar(accion, false, window, cx);
        } else {
            return;
        }
        cx.notify();
    }

    /// Hace lo que pide una acción, venga del teclado o del menú.
    fn ejecutar(
        &mut self,
        accion: Accion,
        desde_menu: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match accion {
            // F9: pregunta cuántos segundos; F9 otra vez (o Enter) guarda lo elegido.
            Accion::Clip => match (self.grabar, self.menu.duracion_elegida()) {
                (None, _) => {
                    self.avisar(t!("capture.menu.obs_apagado"));
                    self.menu.cerrar();
                }
                (Some(g), Some(s)) => {
                    g.guardar_clip_de(s);
                    self.menu.clip_guardado(s);
                }
                (Some(_), None) => self.menu.abrir_clip(),
            },
            Accion::ClipDe(s) => {
                if let Some(g) = self.grabar {
                    g.guardar_clip_de(s);
                }
                self.menu.clip_guardado(s);
            }
            Accion::Grabar => match self.grabar {
                Some(g) => g.alternar_grabacion(),
                None => self.avisar(t!("capture.menu.obs_apagado")),
            },
            Accion::Directo => match self.grabar {
                Some(g) => {
                    let en_marcha = g.directo().is_some();
                    if self.confirmando_directo() {
                        self.confirmar_directo = None;
                        g.alternar_directo();
                        self.avisar(if en_marcha {
                            t!("capture.aviso.directo_parando")
                        } else {
                            t!("capture.aviso.directo_empezando")
                        });
                    } else {
                        self.confirmar_directo = Some(Instant::now());
                        self.avisar(if en_marcha {
                            t!("capture.aviso.directo_confirmar_parar")
                        } else {
                            t!("capture.aviso.directo_confirmar_empezar")
                        });
                    }
                }
                None => self.avisar(t!("capture.menu.obs_apagado")),
            },
            Accion::Grabaciones => {
                let carpeta = self
                    .grabar
                    .and_then(Grabacion::carpeta)
                    .unwrap_or_else(chiaki_plus::carpetas::videos_del_usuario);
                match grabacion::abrir_carpeta(&carpeta) {
                    Ok(()) => {
                        self.avisar(t!("capture.aviso.grabaciones", carpeta = carpeta.display()));
                    }
                    Err(e) => {
                        tracing::warn!("capture: could not open {}: {e}", carpeta.display());
                        self.avisar(t!(
                            "capture.aviso.grabaciones_error",
                            carpeta = carpeta.display()
                        ));
                    }
                }
            }
            Accion::Colores => {
                self.color = (self.color + 1) % formato::COLORES.len();
                self.color_elegido = true;
                let (m, r) = color_de(self.color);
                if !desde_menu {
                    self.avisar(format!(
                        "{}: {}",
                        t!("capture.menu.colores"),
                        formato::nombre_color(m, r)
                    ));
                }
            }
            Accion::Nitidez
            | Accion::NitidezMas
            | Accion::NitidezMenos
            | Accion::NitidezNivel(_) => {
                self.nitidez = nivel_nitidez(self.nitidez, accion);
                if !desde_menu {
                    let nivel = chiaki_i18n::t(NITIDEZ[self.nitidez].0);
                    self.avisar(t!("capture.nitidez.aviso", nivel = nivel));
                }
            }
            Accion::Sonido => {
                let silencio = !self.comp.silencio.load(Ordering::Relaxed);
                self.comp.silencio.store(silencio, Ordering::Relaxed);
                if !desde_menu {
                    self.avisar(if silencio {
                        t!("capture.aviso.audio_silenciado")
                    } else {
                        t!("capture.aviso.audio_activado")
                    });
                }
            }
            // Extra: desde la barra del menú (clic o arrastre).
            Accion::Volumen(v) => {
                self.comp.volumen.store(v.min(100), Ordering::Relaxed);
                self.comp.silencio.store(false, Ordering::Relaxed);
            }
            Accion::VolumenMas | Accion::VolumenMenos => {
                let actual = self.comp.volumen.load(Ordering::Relaxed);
                let nuevo = cambiar_volumen(actual, accion == Accion::VolumenMas);
                self.comp.volumen.store(nuevo, Ordering::Relaxed);
                if !desde_menu {
                    self.avisar(t!("capture.aviso.volumen", n = nuevo));
                }
            }
            Accion::Estadisticas => {
                self.estadisticas = !self.estadisticas;
                if !desde_menu {
                    self.avisar(if self.estadisticas {
                        t!("capture.aviso.estadisticas_visibles")
                    } else {
                        t!("capture.aviso.estadisticas_ocultas")
                    });
                }
            }
            Accion::PantallaCompleta => window.toggle_fullscreen(),
            Accion::QuitarPantallaCompleta => {
                if window.is_fullscreen() {
                    window.toggle_fullscreen();
                }
            }
            Accion::Ayuda => self.avisar(t!("capture.linux.ayuda")),
            Accion::Salir => cx.quit(),
            Accion::Mas => self.menu.abrir_mas(),
            Accion::Volver => self.menu.al_principal(),
            // Solo en Windows por ahora (ver `disponible`).
            Accion::Captura
            | Accion::Streamer
            | Accion::Mando
            | Accion::Fluidez
            | Accion::Afmf
            | Accion::FluidezMas
            | Accion::FluidezMenos
            | Accion::RtxVsr
            | Accion::RtxHdr
            | Accion::Fsr
            | Accion::Limpio
            | Accion::Informe
            | Accion::InformeDe(_)
            | Accion::InformeParar
            | Accion::Marca
            | Accion::Hdr => {}
        }
        if desde_menu && menu::cierra_al_elegir(accion) {
            self.menu.cerrar();
        }
    }

    /// Cuenta fotogramas y, una vez por segundo, calcula los fps.
    fn medir(&mut self, id: Option<u64>) {
        if let Some(id) = id.filter(|id| *id != self.ultimo_id) {
            self.ultimo_id = id;
            self.mostrados += 1;
        }
        let capturados = self.comp.capturados.load(Ordering::Relaxed);
        let (desde, mostrados_antes, capturados_antes) = self.medida;
        let pasado = desde.elapsed().as_secs_f64();
        if pasado >= 1.0 {
            self.fps = (
                (self.mostrados - mostrados_antes) as f64 / pasado,
                (capturados - capturados_antes) as f64 / pasado,
            );
            self.medida = (Instant::now(), self.mostrados, capturados);
        }
    }

    /// Extra: la barra del volumen: un clic o arrastrar elige el valor (← → de a 10 %).
    fn barra_volumen(&self, v: u32, cx: &Context<Self>) -> impl IntoElement {
        let (limites, al_apretar, al_mover) =
            (self.barra.clone(), self.barra.clone(), self.barra.clone());
        // Valor (0–100) en la posición `x` de la ventana.
        fn valor_en(limites: Option<Bounds<Pixels>>, x: Pixels) -> Option<u32> {
            let b = limites?;
            let fraccion = (x - b.origin.x) / b.size.width;
            fraccion
                .is_finite()
                .then(|| (fraccion.clamp(0.0, 1.0) * 100.0).round() as u32)
        }
        div()
            .id("menu-barra-volumen")
            .relative()
            .w(px(200.0))
            .h(px(22.0))
            .flex_none()
            .flex()
            .items_center()
            .cursor_pointer()
            .child(
                canvas(move |b, _, _| limites.set(Some(b)), |_, (), _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(
                div()
                    .w_full()
                    .h(px(6.0))
                    .rounded_full()
                    .bg(rgba(0xffffff30))
                    .child(
                        div()
                            .h_full()
                            .w(relative(v.min(100) as f32 / 100.0))
                            .rounded_full()
                            .bg(rgb(0xd0d0e0)),
                    ),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |visor, ev: &MouseDownEvent, window, cx| {
                    // Que no llegue a la fila: un clic en ella silencia.
                    cx.stop_propagation();
                    if let Some(v) = valor_en(al_apretar.get(), ev.position.x) {
                        visor.ejecutar(Accion::Volumen(v), true, window, cx);
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(move |visor, ev: &MouseMoveEvent, window, cx| {
                if ev.pressed_button == Some(MouseButton::Left)
                    && let Some(v) = valor_en(al_mover.get(), ev.position.x)
                {
                    visor.ejecutar(Accion::Volumen(v), true, window, cx);
                    cx.notify();
                }
            }))
    }

    /// El menú rápido: título, botón de cerrar, filas y pie.
    fn dibujar_menu(&self, completa: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let filas = self.filas(completa);
        let sel = self.menu.sel.min(filas.len().saturating_sub(1));
        // El pie de Windows habla del mando y de F12; aquí va el de teclado.
        let pie = match self.menu.pagina {
            menu::Pagina::Principal | menu::Pagina::Mas => t!("capture.linux.pie"),
            pagina => menu::pie(pagina),
        };
        let cabecera = div()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(22.0))
                            .child(menu::titulo(self.menu.pagina)),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(rgb(0xa0a0b0))
                            .child(t!("capture.menu.privado")),
                    ),
            )
            .child(
                div()
                    .id("menu-cerrar")
                    .w(px(36.0))
                    .h(px(36.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .cursor_pointer()
                    .text_size(px(22.0))
                    .hover(|s| s.bg(rgba(0xffffff20)))
                    .child("×")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|visor, _ev, _window, cx| {
                            visor.menu.cerrar();
                            cx.notify();
                        }),
                    ),
            );
        let lista = filas.into_iter().enumerate().map(|(i, fila)| {
            let accion = fila.accion;
            div()
                .id(("menu-fila", i))
                .flex()
                .items_center()
                .gap_3()
                .px_3()
                .py_2()
                .rounded_md()
                .cursor_pointer()
                .when(i == sel, |d| d.bg(rgba(0xff4f9a60)))
                .hover(|s| s.bg(rgba(0xffffff18)))
                // Extra: nada se pisa: lo que no cabe se corta con «…».
                .child(div().flex_1().min_w_0().truncate().child(fila.texto))
                .children(fila.barra.map(|v| self.barra_volumen(v, cx)))
                .child(
                    div()
                        .flex_none()
                        .max_w(px(260.0))
                        .truncate()
                        .text_color(rgb(0xd0d0e0))
                        .child(fila.valor),
                )
                .child(
                    div()
                        .w(px(76.0))
                        .flex_none()
                        .whitespace_nowrap()
                        .text_size(px(13.0))
                        .text_color(rgb(0x9090a0))
                        .child(fila.tecla),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |visor, _ev, window, cx| {
                        visor.menu.sel = i;
                        visor.ejecutar(accion, true, window, cx);
                        cx.notify();
                    }),
                )
        });
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(600.0))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_5()
                    .rounded_xl()
                    .bg(rgba(0x14142af0))
                    .border_1()
                    .border_color(rgba(0xffffff30))
                    .text_size(px(17.0))
                    .child(cabecera)
                    .child(div().flex().flex_col().gap_1().children(lista))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(rgb(0x9090a0))
                            .children(pie.lines().map(|l| div().child(l.to_owned()))),
                    ),
            )
    }
}

impl Render for Visor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Siempre el fotograma más nuevo, en cada refresco de la pantalla.
        window.request_animation_frame();
        if self
            .op
            .segundos
            .is_some_and(|s| self.inicio.elapsed() >= Duration::from_secs(s))
        {
            cx.quit();
        }
        // Lo que OBS tenga que decir (no arrancó, se cortó la grabación…).
        if let Some(aviso) = self.grabar.and_then(|g| g.avisos().into_iter().next_back()) {
            self.avisar(aviso.texto);
        }

        let superficie = bloquear(&self.comp.superficie).clone();
        self.medir(superficie.as_ref().map(|s| s.id));
        let estado = bloquear(&self.comp.estado).clone();
        {
            let mut informe = bloquear(&self.informe);
            informe.mostrados = self.mostrados;
            if let EstadoVideo::Capturando { modo, .. } = &estado {
                informe.modo = Some(modo.describir());
                if !self.color_elegido {
                    self.color = color_inicial(modo.sub);
                }
            }
        }

        // Extra: la capturadora abierta dice qué consola es (nombre en los avisos y los clips).
        if let EstadoVideo::Capturando { nombre, .. } = &estado
            && self.consola.abierta(nombre)
        {
            chiaki_plus::clips::poner_consola(self.consola.fuente.etiqueta_archivos());
        }

        // Texto del centro: solo cuando no hay imagen que mostrar.
        let mensaje: Option<String> = match &estado {
            EstadoVideo::Buscando => Some(t!("capture.senal.buscando").to_owned()),
            EstadoVideo::SinCapturadora => Some(t!("capture.senal.sin_capturadora").to_owned()),
            EstadoVideo::Abriendo(nombre) => Some(t!("capture.senal.abriendo", nombre = nombre)),
            EstadoVideo::Error(error) => Some(t!("capture.senal.error", error = error)),
            EstadoVideo::Capturando { .. } if superficie.is_none() => {
                Some(t!("capture.senal.buscando").to_owned())
            }
            EstadoVideo::Capturando { .. } if self.comp.negro.load(Ordering::Relaxed) => {
                // Extra: con el nombre y el consejo de la consola de esta capturadora.
                Some(crate::consola::sin_senal(self.consola.fuente))
            }
            EstadoVideo::Capturando { .. } => None,
        };

        let (matriz, rango) = color_de(self.color);
        let completa = window.is_fullscreen();
        let mut raiz = div()
            .id("visor")
            .track_focus(&self.foco)
            .on_key_down(cx.listener(Self::tecla))
            .size_full()
            .relative()
            .bg(rgb(0x000000))
            .text_color(rgb(0xffffff));
        if let Some(superficie) = superficie {
            raiz = raiz.child(Video {
                superficie,
                color: color_para_gpu(matriz, rango, NITIDEZ[self.nitidez].1),
            });
        }
        if let Some(texto) = mensaje.filter(|_| !self.menu.abierto) {
            raiz = raiz.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .px_6()
                            .py_4()
                            .rounded_lg()
                            .bg(rgba(0x000000b0))
                            .text_size(px(20.0))
                            .text_center()
                            .children(texto.lines().map(|l| div().child(l.to_owned()))),
                    ),
            );
        }
        if self.estadisticas {
            let latencia = bloquear(&self.comp.llegada)
                .map(|l| l.elapsed().as_secs_f64() * 1000.0)
                .unwrap_or(0.0);
            let mut lineas = vec![
                t!(
                    "capture.stats.pantalla",
                    fps = format!("{:.0}", self.fps.0),
                    ms = format!("{latencia:.0}")
                ),
                t!(
                    "capture.stats.capturadora",
                    fps = format!("{:.0}", self.fps.1)
                ),
            ];
            if let EstadoVideo::Capturando { nombre, modo } = &estado {
                lineas.push(format!("{nombre} · {}", modo.describir()));
            }
            raiz = raiz.child(
                div()
                    .absolute()
                    .top_4()
                    .right_4()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .bg(rgba(0x000000b0))
                    .text_size(px(14.0))
                    .children(lineas.into_iter().map(|l| div().child(l))),
            );
        }
        if self.menu.abierto {
            raiz = raiz.child(self.dibujar_menu(completa, cx));
        }
        if let Some((texto, hasta)) = &self.aviso {
            if Instant::now() < *hasta {
                raiz = raiz.child(
                    div()
                        .absolute()
                        .bottom_8()
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .px_4()
                                .py_2()
                                .rounded_lg()
                                .bg(rgba(0x000000c0))
                                .text_size(px(16.0))
                                .child(texto.clone()),
                        ),
                );
            } else {
                self.aviso = None;
            }
        }
        raiz
    }
}

/// El video: ocupa toda la ventana y se pinta ajustado (con franjas si hace falta).
struct Video {
    superficie: Arc<gpui::SurfaceFrame>,
    color: gpui::SurfaceColor,
}

impl IntoElement for Video {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for Video {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let estilo = Style {
            position: gpui::Position::Absolute,
            size: Size {
                width: gpui::relative(1.0).into(),
                height: gpui::relative(1.0).into(),
            },
            ..Style::default()
        };
        (window.request_layout(estilo, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        _cx: &mut App,
    ) {
        let (ancho, alto) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        // La misma cuenta que el visor de Windows: (x, y, ancho, alto) dentro de la ventana.
        let (x, y, w, h) = formato::encajar(
            (self.superficie.width, self.superficie.height),
            (ancho.max(1.0) as u32, alto.max(1.0) as u32),
        );
        let destino = Bounds {
            origin: Point {
                x: bounds.origin.x + px(x),
                y: bounds.origin.y + px(y),
            },
            size: Size {
                width: px(w),
                height: px(h),
            },
        };
        window.paint_surface(destino, self.superficie.clone(), self.color);
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_mjpeg_empieza_en_bt601_completo() {
        assert_eq!(
            color_de(color_inicial(formato::Sub::Mjpg)),
            (Matriz::Bt601, Rango::Completo)
        );
        assert_eq!(
            color_de(color_inicial(formato::Sub::Yuy2)),
            (Matriz::Bt709, Rango::Limitado)
        );
        assert_eq!(
            color_de(color_inicial(formato::Sub::Nv12)),
            (Matriz::Bt709, Rango::Limitado)
        );
    }

    /// Los uniformes del sombreador dan lo mismo que la matriz de `formato::yuv_a_rgb`, que es
    /// la que usa el visor de Windows.
    #[test]
    fn el_color_de_la_gpu_es_el_de_formato() {
        for (m, r) in formato::COLORES {
            let c = color_para_gpu(m, r, 0.0);
            let mat = formato::yuv_a_rgb(m, r);
            for (y, cb, cr) in [
                (16u8, 128u8, 128u8),
                (235, 128, 128),
                (81, 90, 240),
                (145, 54, 34),
            ] {
                let esperado = formato::convertir(&mat, y, cb, cr);
                // Lo que hace `surface_rgb` en shaders.wgsl.
                let yy = (f32::from(y) / 255.0 - c.range[0]) * c.range[1];
                let u = (f32::from(cb) / 255.0 - c.range[3]) * c.range[2];
                let v = (f32::from(cr) / 255.0 - c.range[3]) * c.range[2];
                let rgb = [
                    yy + c.matrix[0] * v,
                    yy - c.matrix[1] * u - c.matrix[2] * v,
                    yy + c.matrix[3] * u,
                ];
                for i in 0..3 {
                    let (a, b) = (rgb[i].clamp(0.0, 1.0), esperado[i].clamp(0.0, 1.0));
                    assert!((a - b).abs() < 0.01, "{m:?} {r:?} canal {i}: {a} vs {b}");
                }
            }
        }
    }

    #[test]
    fn teclas_como_en_windows() {
        assert_eq!(
            accion_de_tecla("f9", false, false, false),
            Some(Accion::Clip)
        );
        assert_eq!(
            accion_de_tecla("f5", false, false, false),
            Some(Accion::Nitidez)
        );
        assert_eq!(
            accion_de_tecla("=", false, false, false),
            Some(Accion::VolumenMas)
        );
        assert_eq!(
            accion_de_tecla("-", false, false, false),
            Some(Accion::VolumenMenos)
        );
        assert_eq!(
            accion_de_tecla("enter", false, true, false),
            Some(Accion::PantallaCompleta)
        );
        assert_eq!(accion_de_tecla("enter", false, false, false), None);
        assert_eq!(
            accion_de_tecla("escape", false, false, true),
            Some(Accion::QuitarPantallaCompleta)
        );
        assert_eq!(accion_de_tecla("escape", false, false, false), None);
        assert_eq!(
            accion_de_tecla("q", true, false, false),
            Some(Accion::Salir)
        );
        assert_eq!(accion_de_tecla("q", false, false, false), None);
        assert_eq!(
            accion_de_tecla("m", false, false, false),
            Some(Accion::Sonido)
        );
        assert_eq!(tecla_de_menu("tab"), Some(TeclaMenu::Alternar));
        assert_eq!(tecla_de_menu("left"), Some(TeclaMenu::Izquierda));
        assert_eq!(tecla_de_menu("space"), Some(TeclaMenu::Aceptar));
        assert_eq!(tecla_de_menu("f9"), None);
    }

    #[test]
    fn nitidez_y_volumen() {
        assert_eq!(nivel_nitidez(3, Accion::Nitidez), 0);
        assert_eq!(nivel_nitidez(0, Accion::Nitidez), 1);
        assert_eq!(nivel_nitidez(3, Accion::NitidezMas), 3);
        assert_eq!(nivel_nitidez(0, Accion::NitidezMenos), 0);
        // «Suave» tiene que activar el sombreador (fuerza mayor que cero).
        assert!(NITIDEZ[1].1 > 0.0 && NITIDEZ[0].1 == 0.0);
        assert_eq!(cambiar_volumen(98, true), 100);
        assert_eq!(cambiar_volumen(3, false), 0);
    }

    /// En el menú solo quedan las filas que hacen algo en Linux, y siguen en el mismo orden.
    #[test]
    fn el_menu_solo_trae_lo_que_funciona() {
        let datos = menu::Datos {
            clips: true,
            grabando: Some(false),
            directo: None,
            confirmar_directo: false,
            carpeta: "Videos".into(),
            streamer: false,
            mando: menu::EstadoMando::Apagado,
            remote_play: false,
            colores: String::new(),
            nitidez: String::new(),
            nitidez_nivel: 0,
            fluidez: String::new(),
            afmf: None,
            rtx_vsr: String::new(),
            rtx_hdr: String::new(),
            fsr: String::new(),
            xess: false,
            nvidia: false,
            silencio: false,
            volumen: 100,
            estadisticas: false,
            completa: false,
            informe: None,
            hdr: String::new(),
        };
        let acciones: Vec<Accion> = menu::filas(&datos)
            .into_iter()
            .map(|f| f.accion)
            .filter(|a| disponible(*a))
            .collect();
        assert_eq!(
            acciones,
            [
                Accion::Clip,
                Accion::Grabar,
                Accion::Directo,
                Accion::Sonido,
                Accion::PantallaCompleta,
                Accion::Estadisticas,
                Accion::Nitidez,
                Accion::Mas,
                Accion::Salir,
            ]
        );
        // Extra: «Más ajustes»: volver, la carpeta y los colores.
        let mas: Vec<Accion> = menu::filas_mas(&datos)
            .into_iter()
            .map(|f| f.accion)
            .filter(|a| disponible(*a))
            .collect();
        assert_eq!(mas, [Accion::Volver, Accion::Grabaciones, Accion::Colores]);
        assert!(!disponible(Accion::Captura) && !disponible(Accion::Fluidez));
    }
}
