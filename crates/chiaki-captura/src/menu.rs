// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Menú rápido del visor: Tab, clic derecho o Select + RB en el mando. Aquí solo va la lógica y
//! la geometría (la misma para dibujar y para el ratón); se dibuja en la capa privada
//! ([`crate::capa`]), así que no sale en la grabación ni en lo que compartes en Discord.
//!
//! F9 abre la página [`Pagina::Clip`]: cuántos segundos guardar (15 s a 5 min). OBS guarda los
//! últimos 5 min en memoria y el clip se recorta a lo elegido.

use chiaki_i18n::t;
use chiaki_plus::grabacion::{CLIP_POR_DEFECTO, DURACIONES};

/// Todo lo que el visor sabe hacer (desde el teclado o desde el menú).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accion {
    /// Abre la página del clip (F9); con ella abierta, guarda lo elegido.
    Clip,
    /// Guarda un clip de los últimos `u32` segundos.
    ClipDe(u32),
    Captura,
    Grabar,
    /// Empieza o para el directo (pide confirmación: pulsar otra vez).
    Directo,
    /// Abre la carpeta de las grabaciones y clips.
    Grabaciones,
    Streamer,
    Mando,
    Colores,
    /// Nitidez AMD FidelityFX CAS: cambia de nivel (F5); ← → en su fila.
    Nitidez,
    NitidezMas,
    NitidezMenos,
    /// Fluidez AMD (F6): imágenes intermedias con AMF FRC.
    Fluidez,
    /// Extra: AFMF del driver de AMD mientras el visor está abierto (solo desde el menú).
    Afmf,
    /// Extra: NVIDIA RTX Video Super Resolution (F7).
    RtxVsr,
    /// Extra: NVIDIA RTX Video HDR (F8).
    RtxHdr,
    /// Extra: AMD FSR 4 con flujo óptico (F7 sin NVIDIA).
    Fsr,
    Sonido,
    VolumenMas,
    VolumenMenos,
    /// Extra: pone el volumen (0–100 %) desde la barra de su fila (clic o arrastre del ratón).
    Volumen(u32),
    Estadisticas,
    PantallaCompleta,
    QuitarPantallaCompleta,
    Ayuda,
    Limpio,
    Salir,
}

/// ¿Se cierra el menú al elegir esta acción en él (clic, Enter o ✕ en el mando)? Casi nunca:
/// el menú queda abierto para ver el valor nuevo y seguir cambiando cosas, y se cierra con Tab,
/// Esc, B, clic derecho o su botón ✕. Solo se cierra con lo que deja el visor (salir, abrir la
/// carpeta de grabaciones) o lo esconde todo (modo limpio).
pub fn cierra_al_elegir(a: Accion) -> bool {
    matches!(a, Accion::Salir | Accion::Grabaciones | Accion::Limpio)
}

/// Estado del mando del PC → PS5 (ver [`crate::mando`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EstadoMando {
    /// Apagado en Ajustes o sin mandos legibles.
    Apagado,
    /// Se conecta al pulsar un botón.
    Esperando,
    Conectando,
    Conectado,
    /// Desconectado desde el menú: no se reconecta solo.
    Pausado,
}

/// Lo que el menú necesita saber para mostrar los valores.
#[derive(Clone, Debug, PartialEq)]
pub struct Datos {
    pub clips: bool,
    pub grabando: Option<bool>,
    /// Directo en marcha: «En directo · 12:34», «Reconectando…» (`None` = no hay).
    pub directo: Option<String>,
    /// Se pulsó «Transmitir en directo» y falta confirmarlo.
    pub confirmar_directo: bool,
    /// Carpeta de las grabaciones, abreviada para la fila.
    pub carpeta: String,
    pub streamer: bool,
    pub mando: EstadoMando,
    /// Extra: la consola de la capturadora puede tener Remote Play (PS5, PS4 o no se sabe). Si
    /// no, no hay fila del control de la PC → PS5.
    pub remote_play: bool,
    pub colores: String,
    /// Nivel de nitidez AMD (Apagada, Suave, Media, Fuerte).
    pub nitidez: String,
    /// Fluidez AMD: «Apagada», «30 → 60», «Solo AMD»…
    pub fluidez: String,
    /// Extra: AFMF del driver: «Encendido», «Como en Adrenalin»… (`None` = la GPU en uso no es
    /// AMD o no está su driver: no hay fila).
    pub afmf: Option<String>,
    /// Extra: RTX Video (NVIDIA): «Apagada», «Activa», «Solo NVIDIA RTX»…
    pub rtx_vsr: String,
    pub rtx_hdr: String,
    /// Extra: AMD FSR 4: «Apagado», «Activo», «Solo AMD»…
    pub fsr: String,
    /// Extra: la GPU en uso es NVIDIA (filas de RTX Video en vez de la fluidez AMD y FSR).
    pub nvidia: bool,
    pub silencio: bool,
    /// Volumen del audio de la consola (0–100 %).
    pub volumen: u32,
    pub estadisticas: bool,
    pub completa: bool,
}

/// Íconos de las filas (fuente Segoe Fluent Icons, o Segoe MDL2 Assets en Windows 10).
pub mod icono {
    pub const CLIP: char = '\u{E8B2}';
    pub const DURACION: char = '\u{E916}';
    pub const CAPTURA: char = '\u{E722}';
    pub const GRABAR: char = '\u{E7C8}';
    pub const DIRECTO: char = '\u{E93E}';
    pub const CARPETA: char = '\u{E8B7}';
    pub const STREAMER: char = '\u{ED1A}';
    pub const MANDO: char = '\u{E7FC}';
    pub const COLORES: char = '\u{E790}';
    pub const NITIDEZ: char = '\u{E7A1}';
    pub const FLUIDEZ: char = '\u{EC4A}';
    /// Extra: AFMF del driver (rayo).
    pub const AFMF: char = '\u{E945}';
    pub const RTX_VSR: char = '\u{E71E}';
    pub const RTX_HDR: char = '\u{E706}';
    /// Ampliar, como RTX Video (nunca salen las dos filas juntas).
    pub const FSR: char = '\u{E71E}';
    pub const VOLUMEN: char = '\u{E767}';
    pub const SILENCIO: char = '\u{E74F}';
    pub const ESTADISTICAS: char = '\u{E9D9}';
    pub const PANTALLA_COMPLETA: char = '\u{E740}';
    pub const SALIR: char = '\u{E7E8}';
    pub const AYUDA: char = '\u{E897}';
    /// Botón ✕ que cierra el menú.
    pub const CERRAR: char = '\u{E711}';
}

/// Una fila del menú.
#[derive(Clone, Debug, PartialEq)]
pub struct Fila {
    pub accion: Accion,
    /// Ícono de la columna de la izquierda (ver [`icono`]).
    pub icono: char,
    pub texto: &'static str,
    pub valor: String,
    /// Atajo de teclado equivalente (se muestra en gris).
    pub tecla: &'static str,
    /// Extra: la fila es una barra deslizante con este valor (0–100): el volumen.
    pub barra: Option<u32>,
}

pub fn filas(d: &Datos) -> Vec<Fila> {
    let si_no = |v: bool| {
        if v {
            t!("capture.menu.si")
        } else {
            t!("capture.menu.no")
        }
        .to_owned()
    };
    let fila = |accion, icono, texto, valor: String, tecla| Fila {
        accion,
        icono,
        texto,
        valor,
        tecla,
        barra: None,
    };
    let mut v = vec![
        fila(
            Accion::Clip,
            icono::CLIP,
            t!("capture.menu.clip"),
            if d.clips {
                t!("capture.menu.clip_rango")
            } else {
                t!("capture.menu.obs_apagado")
            }
            .to_owned(),
            "F9",
        ),
        fila(
            Accion::Captura,
            icono::CAPTURA,
            t!("capture.menu.captura"),
            String::new(),
            "F12",
        ),
        fila(
            Accion::Grabar,
            icono::GRABAR,
            t!("capture.menu.grabar"),
            match d.grabando {
                Some(true) => t!("capture.menu.grabando").to_owned(),
                Some(false) => t!("capture.menu.no").to_owned(),
                None => "…".to_owned(),
            },
            "",
        ),
        fila(
            Accion::Directo,
            icono::DIRECTO,
            t!("capture.menu.directo"),
            match (d.confirmar_directo, &d.directo) {
                (true, Some(_)) => t!("capture.menu.directo_parar").to_owned(),
                (true, None) => t!("capture.menu.directo_empezar").to_owned(),
                (false, Some(t)) => t.clone(),
                (false, None) => t!("capture.menu.no").to_owned(),
            },
            "",
        ),
        fila(
            Accion::Grabaciones,
            icono::CARPETA,
            t!("capture.menu.grabaciones"),
            d.carpeta.clone(),
            "",
        ),
        fila(
            Accion::Streamer,
            icono::STREAMER,
            t!("capture.menu.streamer"),
            si_no(d.streamer),
            "",
        ),
        fila(
            Accion::Mando,
            icono::MANDO,
            t!("capture.menu.mando"),
            match d.mando {
                EstadoMando::Apagado => t!("capture.menu.mando_apagado"),
                EstadoMando::Esperando => t!("capture.menu.mando_esperando"),
                EstadoMando::Conectando => t!("capture.menu.mando_conectando"),
                EstadoMando::Conectado => t!("capture.menu.mando_conectado"),
                EstadoMando::Pausado => t!("capture.menu.mando_pausado"),
            }
            .to_owned(),
            "",
        ),
        fila(
            Accion::Colores,
            icono::COLORES,
            t!("capture.menu.colores"),
            d.colores.clone(),
            "F2",
        ),
        fila(
            Accion::Nitidez,
            icono::NITIDEZ,
            t!("capture.menu.nitidez"),
            d.nitidez.clone(),
            "F5 · ← →",
        ),
        fila(
            Accion::Fluidez,
            icono::FLUIDEZ,
            t!("capture.menu.fluidez"),
            d.fluidez.clone(),
            "F6",
        ),
        fila(
            Accion::Afmf,
            icono::AFMF,
            t!("capture.menu.afmf"),
            d.afmf.clone().unwrap_or_default(),
            "",
        ),
        fila(
            Accion::Fsr,
            icono::FSR,
            t!("capture.menu.fsr"),
            d.fsr.clone(),
            "F7",
        ),
        fila(
            Accion::RtxVsr,
            icono::RTX_VSR,
            t!("capture.menu.rtx_vsr"),
            d.rtx_vsr.clone(),
            "F7",
        ),
        fila(
            Accion::RtxHdr,
            icono::RTX_HDR,
            t!("capture.menu.rtx_hdr"),
            d.rtx_hdr.clone(),
            "F8",
        ),
        fila(
            Accion::Sonido,
            if d.silencio {
                icono::SILENCIO
            } else {
                icono::VOLUMEN
            },
            t!("capture.menu.volumen"),
            if d.silencio {
                t!("capture.menu.silenciado").to_owned()
            } else {
                t!("capture.menu.volumen_valor", n = d.volumen)
            },
            "← →",
        ),
        fila(
            Accion::Estadisticas,
            icono::ESTADISTICAS,
            t!("capture.menu.estadisticas"),
            si_no(d.estadisticas),
            "F4",
        ),
        fila(
            Accion::PantallaCompleta,
            icono::PANTALLA_COMPLETA,
            t!("capture.menu.completa"),
            si_no(d.completa),
            "F11",
        ),
        fila(
            Accion::Salir,
            icono::SALIR,
            t!("capture.menu.salir"),
            String::new(),
            "Ctrl+Q",
        ),
    ];
    // Extra: el volumen es una barra deslizante; silenciado queda solo el texto (un clic en la
    // fila vuelve a activar el sonido y aparece la barra).
    for f in &mut v {
        if f.accion == Accion::Sonido && !d.silencio {
            f.barra = Some(d.volumen.min(100));
        }
    }
    // Extra: solo lo que sirve con la GPU en uso (y así el menú cabe en 1080p): con una NVIDIA,
    // RTX Video y no la fluidez AMD (F6 sigue respondiendo y avisa); con otras, como antes (y
    // AMD FSR 4, con F7).
    v.retain(|f| match f.accion {
        Accion::Fluidez | Accion::Fsr => !d.nvidia,
        Accion::Afmf => !d.nvidia && d.afmf.is_some(),
        Accion::RtxVsr | Accion::RtxHdr => d.nvidia,
        // Extra: el control de la PC va por Remote Play: con otra consola no sirve.
        Accion::Mando => d.remote_play,
        _ => true,
    });
    v
}

/// Página del menú.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pagina {
    #[default]
    Principal,
    /// F9: cuántos segundos guardar.
    Clip,
}

fn texto_duracion(s: u32) -> &'static str {
    match s {
        15 => t!("capture.clip.s15"),
        30 => t!("capture.clip.s30"),
        60 => t!("capture.clip.s60"),
        120 => t!("capture.clip.s120"),
        300 => t!("capture.clip.s300"),
        _ => t!("capture.clip.otro"),
    }
}

/// Filas de la página del clip, de la más corta a la más larga.
pub fn filas_clip() -> Vec<Fila> {
    DURACIONES
        .iter()
        .map(|&s| Fila {
            accion: Accion::ClipDe(s),
            icono: icono::DURACION,
            texto: texto_duracion(s),
            valor: String::new(),
            tecla: "",
            barra: None,
        })
        .collect()
}

pub fn filas_de(p: Pagina, d: &Datos) -> Vec<Fila> {
    match p {
        Pagina::Principal => filas(d),
        Pagina::Clip => filas_clip(),
    }
}

pub fn titulo(p: Pagina) -> &'static str {
    match p {
        Pagina::Principal => t!("capture.menu.titulo"),
        Pagina::Clip => t!("capture.menu.titulo_clip"),
    }
}

pub fn pie(p: Pagina) -> &'static str {
    match p {
        Pagina::Principal => t!("capture.menu.pie"),
        Pagina::Clip => t!("capture.menu.pie_clip"),
    }
}

/// Fila de la duración `s` en la página del clip.
fn fila_de_duracion(s: u32) -> usize {
    DURACIONES.iter().position(|&d| d == s).unwrap_or(0)
}

/// Teclas del menú (del teclado o traducidas del mando).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TeclaMenu {
    Alternar,
    Arriba,
    Abajo,
    /// ← y → solo hacen algo en las filas de volumen y nitidez.
    Izquierda,
    Derecha,
    Aceptar,
    Cerrar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Menu {
    pub abierto: bool,
    pub sel: usize,
    pub pagina: Pagina,
    /// Duración elegida la última vez (la página del clip abre en ella).
    pub clip: u32,
    /// Fila del menú principal mientras se está en la página del clip.
    sel_principal: usize,
    /// La página del clip se abrió desde el menú principal (B vuelve a él).
    desde_principal: bool,
}

impl Default for Menu {
    fn default() -> Self {
        Menu {
            abierto: false,
            sel: 0,
            pagina: Pagina::Principal,
            clip: CLIP_POR_DEFECTO,
            sel_principal: 0,
            desde_principal: false,
        }
    }
}

impl Menu {
    /// F9: la página del clip, en la última duración elegida.
    pub fn abrir_clip(&mut self) {
        if self.pagina != Pagina::Clip {
            self.desde_principal = self.abierto;
            self.sel_principal = self.sel;
        }
        self.abierto = true;
        self.pagina = Pagina::Clip;
        self.sel = fila_de_duracion(self.clip);
    }

    /// Duración elegida en la página del clip (F9 otra vez = guardar esa).
    pub fn duracion_elegida(&self) -> Option<u32> {
        (self.abierto && self.pagina == Pagina::Clip)
            .then(|| DURACIONES.get(self.sel).copied())
            .flatten()
    }

    /// Se guardó un clip de `s` segundos: se recuerda. Si la página del clip se abrió desde el
    /// menú, se vuelve a él (sigue abierto); si se abrió con F9 en pleno juego, se cierra.
    pub fn clip_guardado(&mut self, s: u32) {
        self.clip = s;
        if self.desde_principal {
            self.volver();
        } else {
            self.cerrar();
        }
    }

    pub fn cerrar(&mut self) {
        self.abierto = false;
        self.volver();
    }

    /// De la página del clip al menú principal (sin cerrarlo).
    fn volver(&mut self) {
        if self.pagina == Pagina::Clip {
            self.pagina = Pagina::Principal;
            self.sel = self.sel_principal;
            self.desde_principal = false;
        }
    }

    /// Aplica una tecla; devuelve la acción elegida (con `Aceptar`).
    pub fn tecla(&mut self, t: TeclaMenu, filas: &[Fila]) -> Option<Accion> {
        let n = filas.len().max(1);
        match t {
            TeclaMenu::Alternar if self.abierto => self.cerrar(),
            TeclaMenu::Alternar => self.abierto = true,
            _ if !self.abierto => {}
            TeclaMenu::Arriba => self.sel = (self.sel + n - 1) % n,
            TeclaMenu::Abajo => self.sel = (self.sel + 1) % n,
            TeclaMenu::Cerrar if self.pagina == Pagina::Clip && self.desde_principal => {
                self.volver()
            }
            TeclaMenu::Cerrar => self.cerrar(),
            TeclaMenu::Aceptar => return filas.get(self.sel).map(|f| f.accion),
            TeclaMenu::Izquierda | TeclaMenu::Derecha => {
                let mas = t == TeclaMenu::Derecha;
                return match filas.get(self.sel).map(|f| f.accion) {
                    Some(Accion::Sonido) if mas => Some(Accion::VolumenMas),
                    Some(Accion::Sonido) => Some(Accion::VolumenMenos),
                    Some(Accion::Nitidez) if mas => Some(Accion::NitidezMas),
                    Some(Accion::Nitidez) => Some(Accion::NitidezMenos),
                    _ => None,
                };
            }
        }
        None
    }
}

/// Rectángulo en píxeles de referencia (pantalla de 1920×1080).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contiene(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

/// Alto de referencia: todo se dibuja como en 1080p y se escala.
pub const ALTO_REF: f32 = 1080.0;
/// Ancho del panel: ícono + texto + valor + tecla (los textos en inglés son más largos).
const ANCHO_PANEL: f32 = 680.0;
const ALTO_FILA: f32 = 58.0;
const ALTO_TITULO: f32 = 76.0;
const ALTO_PIE: f32 = 56.0;
const MARGEN: f32 = 56.0;

/// Escala de la pantalla real respecto a la de referencia.
pub fn escala(ancho: f32, alto: f32) -> f32 {
    (alto / ALTO_REF).min(ancho / 1920.0).clamp(0.35, 3.0)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Disposicion {
    pub panel: Rect,
    pub titulo: Rect,
    /// Botón ✕ arriba a la derecha: cierra el menú.
    pub cerrar: Rect,
    pub filas: Vec<Rect>,
    pub pie: Rect,
}

/// Lado del botón ✕ del menú.
const LADO_CERRAR: f32 = 44.0;

/// Geometría del menú para un área de `ancho`×`alto` en unidades de referencia.
pub fn disponer(ancho: f32, alto: f32, n: usize) -> Disposicion {
    let h = ALTO_TITULO + ALTO_FILA * n as f32 + ALTO_PIE + 16.0;
    let x = MARGEN.min((ancho - ANCHO_PANEL).max(0.0) / 2.0);
    // Centrado, con 8 de margen arriba si sobra sitio; si no, el margen se achica para que el
    // panel no se salga por abajo.
    let y = ((alto - h) / 2.0).max(8.0f32.min(alto - h)).max(0.0);
    let panel = Rect {
        x,
        y,
        w: ANCHO_PANEL,
        h,
    };
    // El título deja sitio al botón ✕ (el texto «privado» va alineado a su derecha).
    let titulo = Rect {
        x: x + 28.0,
        y,
        w: ANCHO_PANEL - 56.0 - LADO_CERRAR - 8.0,
        h: ALTO_TITULO,
    };
    let cerrar = Rect {
        x: x + ANCHO_PANEL - 16.0 - LADO_CERRAR,
        y: y + (ALTO_TITULO - LADO_CERRAR) / 2.0,
        w: LADO_CERRAR,
        h: LADO_CERRAR,
    };
    let filas = (0..n)
        .map(|i| Rect {
            x: x + 12.0,
            y: y + ALTO_TITULO + ALTO_FILA * i as f32,
            w: ANCHO_PANEL - 24.0,
            h: ALTO_FILA - 4.0,
        })
        .collect();
    let pie = Rect {
        x: x + 28.0,
        y: y + ALTO_TITULO + ALTO_FILA * n as f32 + 8.0,
        w: ANCHO_PANEL - 56.0,
        h: ALTO_PIE,
    };
    Disposicion {
        panel,
        titulo,
        cerrar,
        filas,
        pie,
    }
}

/// Qué hay bajo el ratón en el menú abierto (coordenadas de la ventana en píxeles reales).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BajoRaton {
    Fila(usize),
    Cerrar,
    /// Dentro del panel, pero en el título, el pie o un hueco.
    Panel,
    Fuera,
}

pub fn bajo_raton(ancho: f32, alto: f32, n: usize, x: f32, y: f32) -> BajoRaton {
    let e = escala(ancho, alto);
    let d = disponer(ancho / e, alto / e, n);
    let (x, y) = (x / e, y / e);
    if d.cerrar.contiene(x, y) {
        BajoRaton::Cerrar
    } else if let Some(i) = d.filas.iter().position(|r| r.contiene(x, y)) {
        BajoRaton::Fila(i)
    } else if d.panel.contiene(x, y) {
        BajoRaton::Panel
    } else {
        BajoRaton::Fuera
    }
}

/// Fila bajo el ratón (coordenadas de la ventana en píxeles reales).
pub fn fila_en(ancho: f32, alto: f32, n: usize, x: f32, y: f32) -> Option<usize> {
    match bajo_raton(ancho, alto, n, x, y) {
        BajoRaton::Fila(i) => Some(i),
        _ => None,
    }
}

/// Extra: dónde empieza la barra del volumen dentro de su fila (tras el ícono y el nombre; el
/// más largo, «Lautstärke», acaba antes).
const BARRA_X: f32 = 220.0;
/// Extra: lo que queda a la derecha de la barra: el valor («100 %») y la tecla («← →»).
const BARRA_DERECHA: f32 = 178.0;

/// Extra: la barra del volumen dentro de la fila `fila` (la misma para dibujar y para el ratón).
pub fn barra(fila: Rect) -> Rect {
    Rect {
        x: fila.x + BARRA_X,
        w: (fila.w - BARRA_X - BARRA_DERECHA).max(40.0),
        ..fila
    }
}

/// Extra: valor (0–100) de la barra `b` con el ratón en `x`; fuera de ella, el extremo más
/// cercano (al arrastrar más allá).
pub fn valor_en_barra(b: Rect, x: f32) -> u32 {
    (((x - b.x) / b.w).clamp(0.0, 1.0) * 100.0).round() as u32
}

/// Extra: la barra bajo el ratón: su fila y el valor en ese punto (coordenadas de la ventana en
/// píxeles reales). Se acierta un poco por fuera de lo dibujado, para que sea fácil.
pub fn barra_en(ancho: f32, alto: f32, filas: &[Fila], x: f32, y: f32) -> Option<(usize, u32)> {
    let e = escala(ancho, alto);
    let d = disponer(ancho / e, alto / e, filas.len());
    let (x, y) = (x / e, y / e);
    filas
        .iter()
        .zip(&d.filas)
        .enumerate()
        .find_map(|(i, (f, r))| {
            let b = barra(*r);
            let zona = Rect {
                x: b.x - 12.0,
                w: b.w + 24.0,
                ..b
            };
            (f.barra.is_some() && zona.contiene(x, y)).then(|| (i, valor_en_barra(b, x)))
        })
}

/// Extra: valor de la barra de la fila `i` con el ratón en `x` (píxeles reales) mientras se
/// arrastra, aunque se haya salido de la barra.
pub fn arrastrar_barra(ancho: f32, alto: f32, n: usize, i: usize, x: f32) -> Option<u32> {
    let e = escala(ancho, alto);
    let d = disponer(ancho / e, alto / e, n);
    d.filas.get(i).map(|r| valor_en_barra(barra(*r), x / e))
}

/// Extra: ancho mínimo de un aviso, y el que hace falta libre al lado del menú para ponerlo ahí.
const AVISO_MIN: f32 = 360.0;

/// Extra: sitio de un aviso con un texto de `ancho_texto` en una pantalla de `ancho`×`alto`
/// (unidades de referencia): abajo, o en el medio si es `centrado`. Con el menú abierto (`panel`)
/// va en el espacio libre a su derecha para no taparlo (antes tapaba «Salir» y la ayuda); si no
/// queda sitio al lado, como siempre.
pub fn sitio_aviso(
    ancho: f32,
    alto: f32,
    panel: Option<Rect>,
    ancho_texto: f32,
    centrado: bool,
) -> Rect {
    let (izq, der) = match panel {
        Some(p) if ancho - 24.0 - (p.x + p.w + 24.0) >= AVISO_MIN => {
            (p.x + p.w + 24.0, ancho - 24.0)
        }
        _ => (ancho * 0.07, ancho * 0.93),
    };
    let franja = (der - izq).min(1200.0);
    let w = if centrado {
        franja
    } else {
        (ancho_texto + 48.0).clamp(AVISO_MIN.min(franja), franja)
    };
    let h = if centrado { 190.0 } else { 64.0 };
    Rect {
        x: izq + (der - izq - w) / 2.0,
        y: if centrado {
            (alto - h) / 2.0
        } else {
            alto - h - 40.0
        },
        w,
        h,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn datos() -> Datos {
        Datos {
            clips: true,
            grabando: Some(true),
            directo: None,
            confirmar_directo: false,
            carpeta: "Grabaciones".into(),
            streamer: false,
            mando: EstadoMando::Conectado,
            remote_play: true,
            colores: "BT.709 limitado".into(),
            nitidez: "Media".into(),
            fluidez: "Apagada".into(),
            afmf: None,
            rtx_vsr: "Apagada".into(),
            rtx_hdr: "Apagada".into(),
            fsr: "Apagada".into(),
            nvidia: true,
            silencio: false,
            volumen: 100,
            estadisticas: false,
            completa: true,
        }
    }

    /// Extra: con una AMD (fluidez, AFMF y FSR) y el control de la PC, el menú cabe en 1080p.
    #[test]
    fn el_menu_de_amd_cabe_en_1080p() {
        let mut d = datos();
        d.nvidia = false;
        d.afmf = Some("Como en Adrenalin".into());
        let n = filas(&d).len();
        let p = disponer(1920.0, ALTO_REF, n).panel;
        assert!(p.y >= 0.0 && p.y + p.h <= ALTO_REF, "{n} filas: {p:?}");
        // Con sitio de sobra, sigue centrado.
        let p = disponer(1920.0, ALTO_REF, 5).panel;
        assert!((p.y - (ALTO_REF - p.h) / 2.0).abs() < 0.01);
    }

    /// Extra: la fila de AFMF sale solo con una AMD que tiene el driver, tras la fluidez.
    #[test]
    fn fila_de_afmf_solo_con_amd() {
        let mut d = datos();
        let hay = |d: &Datos| filas(d).iter().any(|f| f.accion == Accion::Afmf);
        assert!(!hay(&d), "NVIDIA");
        d.nvidia = false;
        assert!(!hay(&d), "sin driver de AMD");
        d.afmf = Some("Como en Adrenalin".into());
        let f = filas(&d);
        let i = f.iter().position(|f| f.accion == Accion::Afmf).expect("fila");
        assert_eq!(f[i - 1].accion, Accion::Fluidez);
        assert_eq!(f[i].valor, "Como en Adrenalin");
        assert!(!cierra_al_elegir(Accion::Afmf));
    }

    #[test]
    fn navega_y_elige() {
        let f = filas(&datos());
        let mut m = Menu::default();
        assert_eq!(m.tecla(TeclaMenu::Abajo, &f), None);
        assert_eq!(m.sel, 0, "cerrado no se mueve");
        m.tecla(TeclaMenu::Alternar, &f);
        assert!(m.abierto);
        m.tecla(TeclaMenu::Arriba, &f);
        assert_eq!(f[m.sel].accion, Accion::Salir, "da la vuelta");
        m.tecla(TeclaMenu::Abajo, &f);
        m.tecla(TeclaMenu::Abajo, &f);
        assert_eq!(m.tecla(TeclaMenu::Aceptar, &f), Some(Accion::Captura));
        assert_eq!(
            m.tecla(TeclaMenu::Derecha, &f),
            None,
            "← → solo en volumen y nitidez"
        );
        m.sel = f.iter().position(|x| x.accion == Accion::Nitidez).unwrap();
        assert_eq!(m.tecla(TeclaMenu::Derecha, &f), Some(Accion::NitidezMas));
        assert_eq!(
            m.tecla(TeclaMenu::Izquierda, &f),
            Some(Accion::NitidezMenos)
        );
        assert_eq!(m.tecla(TeclaMenu::Aceptar, &f), Some(Accion::Nitidez));
        m.sel = f.iter().position(|x| x.accion == Accion::Sonido).unwrap();
        assert_eq!(m.tecla(TeclaMenu::Derecha, &f), Some(Accion::VolumenMas));
        assert_eq!(
            m.tecla(TeclaMenu::Izquierda, &f),
            Some(Accion::VolumenMenos)
        );
        assert_eq!(
            m.tecla(TeclaMenu::Aceptar, &f),
            Some(Accion::Sonido),
            "A silencia"
        );
        m.tecla(TeclaMenu::Cerrar, &f);
        assert!(!m.abierto);
        assert_eq!(m.tecla(TeclaMenu::Aceptar, &f), None);
    }

    #[test]
    fn valores_legibles() {
        let mut d = datos();
        let f = filas(&d);
        let valor = |f: &[Fila], a: Accion| f.iter().find(|x| x.accion == a).unwrap().valor.clone();
        assert_eq!(valor(&f, Accion::Grabar), t!("capture.menu.grabando"));
        assert_eq!(valor(&f, Accion::Mando), t!("capture.menu.mando_conectado"));
        assert_eq!(valor(&f, Accion::PantallaCompleta), t!("capture.menu.si"));
        assert_eq!(
            valor(&f, Accion::Sonido),
            t!("capture.menu.volumen_valor", n = 100)
        );
        assert_eq!(valor(&f, Accion::Estadisticas), t!("capture.menu.no"));
        let icono = |f: &[Fila], a: Accion| f.iter().find(|x| x.accion == a).unwrap().icono;
        assert_eq!(icono(&f, Accion::Sonido), icono::VOLUMEN);
        d.grabando = None;
        d.clips = false;
        d.mando = EstadoMando::Esperando;
        d.silencio = true;
        let f = filas(&d);
        assert_eq!(valor(&f, Accion::Clip), t!("capture.menu.obs_apagado"));
        assert_eq!(valor(&f, Accion::Grabar), "…");
        assert_eq!(valor(&f, Accion::Mando), t!("capture.menu.mando_esperando"));
        // Extra: con una consola sin Remote Play (PS3, Xbox…) no hay fila del control.
        let sin_rp = Datos {
            remote_play: false,
            ..d.clone()
        };
        assert!(!filas(&sin_rp).iter().any(|x| x.accion == Accion::Mando));
        assert_eq!(valor(&f, Accion::Sonido), t!("capture.menu.silenciado"));
        assert_eq!(icono(&f, Accion::Sonido), icono::SILENCIO);
        // Directo: apagado, confirmación y en marcha.
        assert_eq!(valor(&f, Accion::Directo), t!("capture.menu.no"));
        d.confirmar_directo = true;
        assert_eq!(
            valor(&filas(&d), Accion::Directo),
            t!("capture.menu.directo_empezar")
        );
        d.directo = Some("En directo · 12:34".into());
        assert_eq!(
            valor(&filas(&d), Accion::Directo),
            t!("capture.menu.directo_parar")
        );
        d.confirmar_directo = false;
        assert_eq!(valor(&filas(&d), Accion::Directo), "En directo · 12:34");
        // El panel sigue cabiendo en 1080p.
        let n = filas(&d).len();
        let p = disponer(1920.0, 1080.0, n).panel;
        assert!(p.y + p.h <= 1080.0, "{n} filas no caben");
    }

    #[test]
    fn f9_pregunta_cuantos_segundos() {
        let d = datos();
        let mut m = Menu::default();
        // F9 con el menú cerrado: página del clip en 30 s.
        m.abrir_clip();
        assert!(m.abierto && m.pagina == Pagina::Clip);
        let f = filas_de(m.pagina, &d);
        assert_eq!(f.len(), DURACIONES.len());
        assert_eq!(f[m.sel].accion, Accion::ClipDe(30));
        assert_eq!(m.duracion_elegida(), Some(30));
        m.tecla(TeclaMenu::Abajo, &f);
        m.tecla(TeclaMenu::Abajo, &f);
        assert_eq!(m.tecla(TeclaMenu::Aceptar, &f), Some(Accion::ClipDe(120)));
        m.clip_guardado(120);
        assert!(!m.abierto && m.pagina == Pagina::Principal);
        // La próxima vez abre en la última elegida, y B cierra del todo.
        m.abrir_clip();
        assert_eq!(m.duracion_elegida(), Some(120));
        m.tecla(TeclaMenu::Cerrar, &f);
        assert!(!m.abierto && m.pagina == Pagina::Principal);
        assert_eq!(m.duracion_elegida(), None);
    }

    #[test]
    fn desde_el_menu_b_vuelve_al_menu() {
        let d = datos();
        let mut m = Menu::default();
        let principal = filas(&d);
        m.tecla(TeclaMenu::Alternar, &principal);
        m.sel = 2;
        assert_eq!(principal[0].accion, Accion::Clip);
        m.abrir_clip();
        m.tecla(TeclaMenu::Cerrar, &filas_de(m.pagina, &d));
        assert!(m.abierto && m.pagina == Pagina::Principal);
        assert_eq!(m.sel, 2, "vuelve a la fila donde estaba");
        // Tab cierra todo, también desde la página del clip.
        m.abrir_clip();
        m.tecla(TeclaMenu::Alternar, &filas_clip());
        assert!(!m.abierto && m.pagina == Pagina::Principal);
    }

    #[test]
    fn duraciones_con_nombre() {
        for f in filas_clip() {
            assert_ne!(
                f.texto,
                t!("capture.clip.otro"),
                "{:?} sin texto propio",
                f.accion
            );
            assert_eq!(f.icono, icono::DURACION);
        }
        assert_eq!(titulo(Pagina::Clip), t!("capture.menu.titulo_clip"));
        assert_eq!(pie(Pagina::Principal), t!("capture.menu.pie"));
    }

    #[test]
    fn elegir_deja_el_menu_abierto() {
        // Las opciones dejan el menú abierto (se ve el valor nuevo); se cierra con Tab, Esc, B,
        // clic derecho o ✕. Solo lo que deja el visor o lo esconde todo lo cierra.
        for a in [
            Accion::Clip,
            Accion::ClipDe(30),
            Accion::Captura,
            Accion::Grabar,
            Accion::Directo,
            Accion::Streamer,
            Accion::Colores,
            Accion::Nitidez,
            Accion::NitidezMenos,
            Accion::Fluidez,
            Accion::Afmf,
            Accion::RtxVsr,
            Accion::RtxHdr,
            Accion::Fsr,
            Accion::Sonido,
            Accion::VolumenMas,
            Accion::Mando,
            Accion::PantallaCompleta,
            Accion::QuitarPantallaCompleta,
            Accion::Estadisticas,
            Accion::Ayuda,
        ] {
            assert!(!cierra_al_elegir(a), "{a:?}");
        }
        for a in [Accion::Salir, Accion::Grabaciones, Accion::Limpio] {
            assert!(cierra_al_elegir(a), "{a:?}");
        }
    }

    #[test]
    fn clip_guardado_desde_el_menu_vuelve_al_menu() {
        let d = datos();
        let mut m = Menu::default();
        m.tecla(TeclaMenu::Alternar, &filas(&d));
        m.sel = 3;
        m.abrir_clip();
        m.clip_guardado(60);
        assert!(m.abierto && m.pagina == Pagina::Principal, "sigue abierto");
        assert_eq!(m.sel, 3, "en la fila donde estaba");
        // Con F9 en pleno juego (menú cerrado), guardar cierra.
        m.cerrar();
        m.abrir_clip();
        m.clip_guardado(60);
        assert!(!m.abierto);
    }

    #[test]
    fn boton_cerrar_y_raton() {
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1280.0, 720.0)] {
            let e = escala(w, h);
            let d = disponer(w / e, h / e, 12);
            // El ✕ está dentro del panel, en la franja del título, y no pisa el texto.
            assert!(d.cerrar.x + d.cerrar.w <= d.panel.x + d.panel.w);
            assert!(d.cerrar.y >= d.panel.y && d.cerrar.y + d.cerrar.h <= d.titulo.y + d.titulo.h);
            assert!(d.titulo.x + d.titulo.w <= d.cerrar.x);
            let centro = |r: Rect| ((r.x + r.w / 2.0) * e, (r.y + r.h / 2.0) * e);
            let (x, y) = centro(d.cerrar);
            assert_eq!(bajo_raton(w, h, 12, x, y), BajoRaton::Cerrar);
            let (x, y) = centro(d.filas[4]);
            assert_eq!(bajo_raton(w, h, 12, x, y), BajoRaton::Fila(4));
            assert_eq!(fila_en(w, h, 12, x, y), Some(4));
            let (x, y) = centro(d.pie);
            assert_eq!(bajo_raton(w, h, 12, x, y), BajoRaton::Panel);
            assert_eq!(bajo_raton(w, h, 12, w - 2.0, h - 2.0), BajoRaton::Fuera);
        }
    }

    #[test]
    fn el_raton_cae_en_su_fila() {
        let n = filas(&datos()).len();
        // A 1080p la escala es 1: la fila 2 empieza en y = panel.y + título + 2 filas.
        let d = disponer(1920.0, 1080.0, n);
        let r = d.filas[2];
        assert_eq!(fila_en(1920.0, 1080.0, n, r.x + 5.0, r.y + 5.0), Some(2));
        assert_eq!(fila_en(1920.0, 1080.0, n, 1800.0, 540.0), None);
        // A 4K todo mide el doble.
        assert_eq!(
            fila_en(3840.0, 2160.0, n, (r.x + 5.0) * 2.0, (r.y + 5.0) * 2.0),
            Some(2)
        );
        // Una ventana pequeña no deja el panel fuera.
        let p = disponer(800.0 / escala(800.0, 450.0), 1000.0, n).panel;
        assert!(p.x >= 0.0);
    }

    /// Extra: el volumen es una barra (con su valor); silenciado, solo el texto.
    #[test]
    fn volumen_con_barra() {
        let mut d = datos();
        d.volumen = 60;
        let barra_de = |d: &Datos| {
            filas(d)
                .into_iter()
                .find(|f| f.accion == Accion::Sonido)
                .unwrap()
                .barra
        };
        assert_eq!(barra_de(&d), Some(60));
        d.volumen = 250;
        assert_eq!(barra_de(&d), Some(100));
        d.silencio = true;
        assert_eq!(barra_de(&d), None);
        assert!(filas(&d).iter().filter(|f| f.barra.is_some()).count() == 0);
        assert!(filas_clip().iter().all(|f| f.barra.is_none()));
    }

    /// Extra: la barra sigue al ratón y no pisa el nombre ni el valor.
    #[test]
    fn la_barra_sigue_al_raton() {
        let f = filas(&datos());
        let i = f.iter().position(|f| f.accion == Accion::Sonido).unwrap();
        for (w, h) in [(1920.0, 1080.0), (3840.0, 2160.0), (1280.0, 720.0)] {
            let e = escala(w, h);
            let d = disponer(w / e, h / e, f.len());
            let r = d.filas[i];
            let b = barra(r);
            // Después del ícono y el nombre (64 + ~120), antes del valor y la tecla.
            assert!(b.x - r.x >= 200.0 && b.x + b.w <= r.x + r.w - 170.0, "{b:?}");
            let medio = (b.y + b.h / 2.0) * e;
            let en = |fr: f32| (b.x + b.w * fr) * e;
            assert_eq!(barra_en(w, h, &f, en(0.25), medio), Some((i, 25)));
            assert_eq!(barra_en(w, h, &f, en(1.0) + 6.0 * e, medio), Some((i, 100)));
            // En el nombre de la fila no es la barra (un clic ahí silencia).
            assert_eq!(barra_en(w, h, &f, (r.x + 80.0) * e, medio), None);
            // Otra fila, tampoco.
            let otra = d.filas[0];
            assert_eq!(barra_en(w, h, &f, en(0.5), (otra.y + 10.0) * e), None);
            // Arrastrando más allá de los extremos.
            assert_eq!(arrastrar_barra(w, h, f.len(), i, 0.0), Some(0));
            assert_eq!(arrastrar_barra(w, h, f.len(), i, w), Some(100));
            assert_eq!(arrastrar_barra(w, h, f.len(), i, en(0.5)), Some(50));
            assert_eq!(arrastrar_barra(w, h, f.len(), 99, en(0.5)), None);
        }
    }

    /// Extra: con el menú abierto el aviso va a su derecha, sin taparlo; sin menú, centrado.
    #[test]
    fn el_aviso_no_tapa_el_menu() {
        let toca = |a: Rect, b: Rect| {
            a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
        };
        let mut d = datos();
        d.nvidia = false;
        d.afmf = Some("Encendido".into());
        let n = filas(&d).len();
        let p = disponer(1920.0, 1080.0, n).panel;
        for texto in [200.0, 700.0, 3000.0] {
            let a = sitio_aviso(1920.0, 1080.0, Some(p), texto, false);
            assert!(!toca(a, p), "{texto}: {a:?} tapa {p:?}");
            assert!(a.x + a.w <= 1920.0 && a.y + a.h <= 1080.0);
            let c = sitio_aviso(1920.0, 1080.0, Some(p), texto, true);
            assert!(!toca(c, p), "centrado {texto}: {c:?}");
        }
        // Sin menú: centrado abajo y del ancho del texto.
        let a = sitio_aviso(1920.0, 1080.0, None, 400.0, false);
        assert!((a.x + a.w / 2.0 - 960.0).abs() < 0.01 && (a.w - 448.0).abs() < 0.01);
        assert!((a.y - (1080.0 - 64.0 - 40.0)).abs() < 0.01);
        // Muy largo: no más que la franja de siempre.
        let a = sitio_aviso(1920.0, 1080.0, None, 5000.0, false);
        assert!(a.w <= 1200.0);
        // Una ventana estrecha (vertical) sin sitio al lado: como siempre.
        let p = disponer(700.0, 1080.0, n).panel;
        let a = sitio_aviso(700.0, 1080.0, Some(p), 300.0, false);
        assert!((a.x + a.w / 2.0 - 350.0).abs() < 0.01);
    }
}
