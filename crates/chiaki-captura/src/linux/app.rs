// SPDX-License-Identifier: AGPL-3.0-only
// Extra: Axolot en Linux.
//! La ventana del visor de la capturadora en Linux.
//!
//! Es un proceso aparte, como en Windows (`axolot --capturadora`), con una sola ventana de
//! gpui: el video se pinta con `paint_surface` (NV12 a la GPU, ver `docs/VIDEO-GPU-LINUX.md`) y
//! encima van los avisos, las estadísticas y el menú, como elementos normales de gpui.
//!
//! La ventana se repinta en cada refresco de pantalla (`request_animation_frame`) y siempre con
//! el fotograma más nuevo: el hilo de video no hace cola.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use chiaki_i18n::t;
use gpui::{
    App, Application, Bounds, Context, Element, ElementId, FocusHandle, GlobalElementId,
    InspectorElementId, IntoElement, KeyDownEvent, LayoutId, Pixels, Point, Render, Size, Style,
    TitlebarOptions, Window, WindowBounds, WindowOptions, div, prelude::*, px, rgb, rgba, size,
};

use super::Compartido;
use crate::formato::{self, Matriz, Rango};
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
                    let visor = cx.new(|cx| Visor::nuevo(comp, informe, op, cx));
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

/// La conversión de color para el sombreador: de la matriz 3×4 de [`formato::yuv_a_rgb`] a los
/// uniformes de `gpui::SurfaceColor` (ver `shaders.wgsl`).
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

/// La vista del visor.
pub struct Visor {
    comp: Arc<Compartido>,
    informe: Arc<std::sync::Mutex<Informe>>,
    op: Opciones,
    pub foco: FocusHandle,
    inicio: Instant,
    /// Índice en [`formato::COLORES`].
    color: usize,
    /// El color lo eligió la persona con F2 (ya no se cambia solo al cambiar de modo).
    color_elegido: bool,
    estadisticas: bool,
    /// Aviso pasajero (texto, hasta cuándo).
    aviso: Option<(String, Instant)>,
    /// Para medir los fotogramas por segundo en pantalla y de la capturadora.
    ultimo_id: u64,
    mostrados: u64,
    medida: (Instant, u64, u64),
    fps: (f64, f64),
}

impl Visor {
    fn nuevo(
        comp: Arc<Compartido>,
        informe: Arc<std::sync::Mutex<Informe>>,
        op: Opciones,
        cx: &mut Context<Self>,
    ) -> Self {
        let ahora = Instant::now();
        Visor {
            comp,
            informe,
            op,
            foco: cx.focus_handle(),
            inicio: ahora,
            color: 0,
            color_elegido: false,
            estadisticas: false,
            aviso: None,
            ultimo_id: 0,
            mostrados: 0,
            medida: (ahora, 0, 0),
            fps: (0.0, 0.0),
        }
    }

    fn avisar(&mut self, texto: impl Into<String>) {
        self.aviso = Some((texto.into(), Instant::now() + Duration::from_secs(3)));
    }

    fn tecla(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        match k.key.as_str() {
            "f11" => window.toggle_fullscreen(),
            "enter" if k.modifiers.alt => window.toggle_fullscreen(),
            "escape" if window.is_fullscreen() => window.toggle_fullscreen(),
            "f2" => {
                self.color = (self.color + 1) % formato::COLORES.len();
                self.color_elegido = true;
                let (m, r) = color_de(self.color);
                self.avisar(format!(
                    "{}: {}",
                    t!("capture.menu.colores"),
                    formato::nombre_color(m, r)
                ));
            }
            "f4" => self.estadisticas = !self.estadisticas,
            "m" if !k.modifiers.control && !k.modifiers.alt => {
                let silencio = !self.comp.silencio.load(Ordering::Relaxed);
                self.comp.silencio.store(silencio, Ordering::Relaxed);
                self.avisar(if silencio {
                    t!("capture.aviso.audio_silenciado")
                } else {
                    t!("capture.aviso.audio_activado")
                });
            }
            "+" | "=" | "-" => {
                let actual = self.comp.volumen.load(Ordering::Relaxed);
                let nuevo = cambiar_volumen(actual, k.key != "-");
                self.comp.volumen.store(nuevo, Ordering::Relaxed);
                self.avisar(t!("capture.aviso.volumen", n = nuevo));
            }
            "q" | "w" if k.modifiers.control => cx.quit(),
            _ => return,
        }
        cx.notify();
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

        let superficie = bloquear(&self.comp.superficie).clone();
        self.medir(superficie.as_ref().map(|s| s.id));
        let estado = bloquear(&self.comp.estado).clone();
        {
            let mut informe = bloquear(&self.informe);
            informe.mostrados = self.mostrados;
            if let EstadoVideo::Capturando { modo, .. } = &estado {
                if !self.color_elegido {
                    self.color = color_inicial(modo.sub);
                }
                informe.modo = Some(modo.describir());
            }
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
                Some(t!("capture.senal.sin_senal").to_owned())
            }
            EstadoVideo::Capturando { .. } => None,
        };

        let (matriz, rango) = color_de(self.color);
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
                color: color_para_gpu(matriz, rango, 0.0),
            });
        }
        if let Some(texto) = mensaje {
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
}
