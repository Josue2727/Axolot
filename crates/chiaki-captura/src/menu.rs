// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Menú rápido del visor: Tab, clic derecho o Select + RB en el mando. Aquí solo va la lógica y
//! la geometría (la misma para dibujar y para el ratón); se dibuja en la capa privada
//! ([`crate::capa`]), así que no sale en la grabación ni en lo que compartes en Discord.
//!
//! Extra: la página principal es una cuadrícula ([`Forma`]): arriba cuatro mosaicos (clip,
//! captura, grabar, directo), el volumen, los interruptores de dos en dos, la nitidez con sus
//! niveles y abajo «Más ajustes» y «Salir». Las flechas (o la cruceta) se mueven por ella; lo
//! que se usa poco va en la página [`Pagina::Mas`].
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
    /// Extra: HDR de la capturadora (en «Más ajustes»): la opción siguiente.
    Hdr,
    /// Nitidez AMD FidelityFX CAS: cambia de nivel (F5); ← → en su fila.
    Nitidez,
    NitidezMas,
    NitidezMenos,
    /// Extra: nitidez a ese nivel (clic en uno de sus botones).
    NitidezNivel(u8),
    /// Fluidez AMD (F6): imágenes intermedias con AMF FRC (enciende o apaga).
    Fluidez,
    /// Extra: el motor de la fluidez, en orden: Apagada → AMF FRC → IA (AMD FSR Frame
    /// Generation 4) y vuelta a empezar (Enter en su botón del menú). `FluidezMenos` va al
    /// revés, sin dar la vuelta.
    FluidezMas,
    FluidezMenos,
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
    /// Extra: abre la página «Más ajustes» (carpeta, colores, control, ayuda).
    Mas,
    /// Extra: de «Más ajustes» al menú principal.
    Volver,
    /// Extra: informe de rendimiento: abre su página (o lo para y guarda si ya se mide).
    Informe,
    /// Extra: empieza a medir `u32` minutos.
    InformeDe(u32),
    /// Extra: para la medición y guarda el informe (control local).
    InformeParar,
    /// Extra: marca en el informe (F10).
    Marca,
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
    /// Extra: el mismo nivel en número (0 = apagada … 3 = fuerte), para sus botones.
    pub nitidez_nivel: u8,
    /// Fluidez AMD: «Apagada», «30 → 60», «Solo AMD», «IA · 60 → 120 fps»…
    pub fluidez: String,
    /// Extra: AFMF del driver: «Encendido», «Como en Adrenalin»… (`None` = la GPU en uso no es
    /// AMD o no está su driver: no hay fila).
    pub afmf: Option<String>,
    /// Extra: RTX Video (NVIDIA): «Apagada», «Activa», «Solo NVIDIA RTX»…
    pub rtx_vsr: String,
    pub rtx_hdr: String,
    /// Extra: AMD FSR 4: «Apagado», «Activo», «Solo AMD»…
    pub fsr: String,
    /// Extra: la fila de F7 amplía con Intel XeSS (otro nombre).
    pub xess: bool,
    /// Extra: la GPU en uso es NVIDIA (filas de RTX Video en vez de la fluidez AMD y FSR).
    pub nvidia: bool,
    pub silencio: bool,
    /// Volumen del audio de la consola (0–100 %).
    pub volumen: u32,
    pub estadisticas: bool,
    pub completa: bool,
    /// Extra: informe de rendimiento en marcha: «1:23 de 5:00» (`None` = no se mide).
    pub informe: Option<String>,
    /// Extra: HDR de la capturadora: «Automático», «HDR de 10 bits · HDR10 (PQ)»… (vacío = no
    /// hay fila).
    pub hdr: String,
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
    /// Extra: modo limpio, sin avisos («no molestar»).
    pub const LIMPIO: char = '\u{E708}';
    /// Extra: «Más ajustes».
    pub const MAS: char = '\u{E713}';
    /// Extra: volver al menú principal.
    pub const VOLVER: char = '\u{E72B}';
    /// Extra: informe de rendimiento (gráfico).
    pub const INFORME: char = '\u{E9D2}';
    /// Extra: HDR de la capturadora (brillo).
    pub const HDR: char = '\u{E706}';
}

/// Extra: cómo va cada opción en la página principal. En las otras páginas (y en Linux) todo es
/// una lista, una fila debajo de otra.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Forma {
    #[default]
    Lista,
    /// Mosaico grande de arriba (clip, captura, grabar, directo), todos en una línea.
    Mosaico,
    /// A todo lo ancho, con su barra deslizante (el volumen).
    Barra,
    /// Botón con su valor, de dos en dos.
    Chip,
    /// A todo lo ancho, con un botón por nivel (la nitidez).
    Niveles,
    /// Abajo del todo, en una línea: «Más ajustes» (ancho) y «Salir».
    Abajo,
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
    /// Extra: dónde y cómo va (ver [`Forma`]).
    pub forma: Forma,
    /// Extra: nombres de sus niveles (la nitidez), del más bajo al más alto, y el elegido.
    pub niveles: Vec<&'static str>,
    pub nivel: usize,
}

fn si_no(v: bool) -> String {
    if v {
        t!("capture.menu.si")
    } else {
        t!("capture.menu.no")
    }
    .to_owned()
}

fn fila(
    accion: Accion,
    icono: char,
    texto: &'static str,
    valor: String,
    tecla: &'static str,
    forma: Forma,
) -> Fila {
    Fila {
        accion,
        icono,
        texto,
        valor,
        tecla,
        barra: None,
        forma,
        niveles: Vec::new(),
        nivel: 0,
    }
}

/// Extra: nombres de los niveles de nitidez (los mismos de F5), del más bajo al más alto.
pub fn niveles_nitidez() -> [&'static str; 4] {
    [
        t!("capture.nitidez.apagada"),
        t!("capture.nitidez.suave"),
        t!("capture.nitidez.media"),
        t!("capture.nitidez.fuerte"),
    ]
}

/// Página principal, en cuadrícula (ver [`Forma`]). Lo que se usa poco (carpeta, colores,
/// control, ayuda) va en [`filas_mas`].
pub fn filas(d: &Datos) -> Vec<Fila> {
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
            Forma::Mosaico,
        ),
        fila(
            Accion::Captura,
            icono::CAPTURA,
            t!("capture.menu.captura"),
            String::new(),
            "F12",
            Forma::Mosaico,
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
            Forma::Mosaico,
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
            Forma::Mosaico,
        ),
        // Extra: el volumen es una barra deslizante; silenciado queda solo el texto (un clic en
        // la fila vuelve a activar el sonido y aparece la barra).
        Fila {
            barra: (!d.silencio).then_some(d.volumen.min(100)),
            ..fila(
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
                Forma::Barra,
            )
        },
        fila(
            Accion::Fluidez,
            icono::FLUIDEZ,
            t!("capture.menu.fluidez"),
            d.fluidez.clone(),
            "F6",
            Forma::Chip,
        ),
        fila(
            Accion::Afmf,
            icono::AFMF,
            t!("capture.menu.afmf"),
            d.afmf.clone().unwrap_or_default(),
            "",
            Forma::Chip,
        ),
        fila(
            Accion::Fsr,
            icono::FSR,
            if d.xess {
                t!("capture.menu.xess")
            } else {
                t!("capture.menu.fsr")
            },
            d.fsr.clone(),
            "F7",
            Forma::Chip,
        ),
        fila(
            Accion::RtxVsr,
            icono::RTX_VSR,
            t!("capture.menu.rtx_vsr"),
            d.rtx_vsr.clone(),
            "F7",
            Forma::Chip,
        ),
        fila(
            Accion::RtxHdr,
            icono::RTX_HDR,
            t!("capture.menu.rtx_hdr"),
            d.rtx_hdr.clone(),
            "F8",
            Forma::Chip,
        ),
        fila(
            Accion::Streamer,
            icono::STREAMER,
            t!("capture.menu.streamer"),
            si_no(d.streamer),
            "",
            Forma::Chip,
        ),
        fila(
            Accion::PantallaCompleta,
            icono::PANTALLA_COMPLETA,
            t!("capture.menu.completa"),
            si_no(d.completa),
            "F11",
            Forma::Chip,
        ),
        fila(
            Accion::Estadisticas,
            icono::ESTADISTICAS,
            t!("capture.menu.estadisticas"),
            si_no(d.estadisticas),
            "F4",
            Forma::Chip,
        ),
        fila(
            Accion::Limpio,
            icono::LIMPIO,
            t!("capture.menu.limpio"),
            String::new(),
            "F3",
            Forma::Chip,
        ),
        Fila {
            niveles: niveles_nitidez().to_vec(),
            nivel: usize::from(d.nitidez_nivel).min(niveles_nitidez().len() - 1),
            ..fila(
                Accion::Nitidez,
                icono::NITIDEZ,
                t!("capture.menu.nitidez"),
                d.nitidez.clone(),
                "F5 · ← →",
                Forma::Niveles,
            )
        },
        fila(
            Accion::Mas,
            icono::MAS,
            t!("capture.menu.mas"),
            "›".to_owned(),
            "",
            Forma::Abajo,
        ),
        fila(
            Accion::Salir,
            icono::SALIR,
            t!("capture.menu.salir"),
            String::new(),
            "Ctrl+Q",
            Forma::Abajo,
        ),
    ];
    // Extra: solo lo que sirve con la GPU en uso: con una NVIDIA, RTX Video y no la fluidez AMD
    // (F6 sigue respondiendo y avisa); con otras, la fluidez, AFMF (con el driver de AMD) y
    // AMD FSR 4, con F7.
    v.retain(|f| match f.accion {
        Accion::Fluidez | Accion::Fsr => !d.nvidia,
        Accion::Afmf => !d.nvidia && d.afmf.is_some(),
        Accion::RtxVsr | Accion::RtxHdr => d.nvidia,
        _ => true,
    });
    v
}

/// Extra: «Más ajustes»: lo que se usa poco, en lista. La primera fila vuelve al menú.
pub fn filas_mas(d: &Datos) -> Vec<Fila> {
    let mut v = vec![
        fila(
            Accion::Volver,
            icono::VOLVER,
            t!("welcome.back"),
            String::new(),
            "",
            Forma::Lista,
        ),
        fila(
            Accion::Grabaciones,
            icono::CARPETA,
            t!("capture.menu.grabaciones"),
            d.carpeta.clone(),
            "",
            Forma::Lista,
        ),
        fila(
            Accion::Colores,
            icono::COLORES,
            t!("capture.menu.colores"),
            d.colores.clone(),
            "F2",
            Forma::Lista,
        ),
        fila(
            Accion::Hdr,
            icono::HDR,
            t!("captura_hdr.titulo"),
            d.hdr.clone(),
            "",
            Forma::Lista,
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
            Forma::Lista,
        ),
        fila(
            Accion::Informe,
            icono::INFORME,
            t!("informe.titulo"),
            d.informe.clone().unwrap_or_default(),
            "",
            Forma::Lista,
        ),
        fila(
            Accion::Ayuda,
            icono::AYUDA,
            t!("capture.menu.ayuda"),
            String::new(),
            "F1",
            Forma::Lista,
        ),
    ];
    // Extra: el control de la PC va por Remote Play: con otra consola no sirve.
    v.retain(|f| f.accion != Accion::Mando || d.remote_play);
    // Extra: HDR de la capturadora, solo donde el visor lo tiene (sin texto, no hay fila).
    v.retain(|f| f.accion != Accion::Hdr || !d.hdr.is_empty());
    v
}

/// Página del menú.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pagina {
    #[default]
    Principal,
    /// F9: cuántos segundos guardar.
    Clip,
    /// Extra: «Más ajustes» (ver [`filas_mas`]).
    Mas,
    /// Extra: informe de rendimiento: cuántos minutos medir.
    Informe,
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
        .map(|&s| {
            fila(
                Accion::ClipDe(s),
                icono::DURACION,
                texto_duracion(s),
                String::new(),
                "",
                Forma::Lista,
            )
        })
        .collect()
}

/// Extra: filas de la página del informe de rendimiento (3, 5 y 10 minutos).
pub fn filas_informe() -> Vec<Fila> {
    // Las filas llevan `&'static str`: los textos con el número se hacen una vez por proceso
    // (el visor no cambia de idioma mientras está abierto).
    static TEXTOS: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
    let textos = TEXTOS.get_or_init(|| {
        chiaki_media::medicion::DURACIONES_MIN
            .iter()
            .map(|&n| &*Box::leak(t!("informe.durante", n = n).into_boxed_str()))
            .collect()
    });
    chiaki_media::medicion::DURACIONES_MIN
        .iter()
        .zip(textos)
        .map(|(&n, &texto)| {
            fila(
                Accion::InformeDe(n),
                icono::DURACION,
                texto,
                String::new(),
                "",
                Forma::Lista,
            )
        })
        .collect()
}

pub fn filas_de(p: Pagina, d: &Datos) -> Vec<Fila> {
    match p {
        Pagina::Principal => filas(d),
        Pagina::Clip => filas_clip(),
        Pagina::Mas => filas_mas(d),
        Pagina::Informe => filas_informe(),
    }
}

pub fn titulo(p: Pagina) -> &'static str {
    match p {
        Pagina::Principal => t!("capture.menu.titulo"),
        Pagina::Clip => t!("capture.menu.titulo_clip"),
        Pagina::Mas => t!("capture.menu.mas"),
        Pagina::Informe => t!("informe.titulo"),
    }
}

pub fn pie(p: Pagina) -> &'static str {
    match p {
        Pagina::Principal | Pagina::Mas => t!("capture.menu.pie"),
        Pagina::Clip => t!("capture.menu.pie_clip"),
        Pagina::Informe => t!("informe.pie_menu"),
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
    /// ← y → ajustan el volumen y la nitidez; en lo demás, van al de al lado.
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
    /// Fila del menú principal mientras se está en otra página.
    sel_principal: usize,
    /// La página del clip se abrió desde el menú (B vuelve a él).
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
        match self.pagina {
            Pagina::Principal => {
                self.desde_principal = self.abierto;
                self.sel_principal = self.sel;
            }
            // Extra: desde «Más ajustes», B vuelve al menú principal.
            Pagina::Mas | Pagina::Informe => self.desde_principal = true,
            Pagina::Clip => {}
        }
        self.abierto = true;
        self.pagina = Pagina::Clip;
        self.sel = fila_de_duracion(self.clip);
    }

    /// Extra: la página «Más ajustes», en su primera opción (la fila 0 vuelve al menú).
    pub fn abrir_mas(&mut self) {
        if self.pagina == Pagina::Principal {
            self.sel_principal = self.sel;
        }
        self.abierto = true;
        self.pagina = Pagina::Mas;
        self.desde_principal = true;
        self.sel = 1;
    }

    /// Extra: la página del informe de rendimiento, en 5 minutos (desde «Más ajustes»).
    pub fn abrir_informe(&mut self) {
        if self.pagina == Pagina::Principal {
            self.sel_principal = self.sel;
        }
        self.abierto = true;
        self.pagina = Pagina::Informe;
        self.desde_principal = true;
        self.sel = chiaki_media::medicion::DURACIONES_MIN
            .iter()
            .position(|&n| n == 5)
            .unwrap_or(0);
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
            self.al_principal();
        } else {
            self.cerrar();
        }
    }

    pub fn cerrar(&mut self) {
        self.abierto = false;
        self.al_principal();
    }

    /// De otra página al menú principal (sin cerrarlo), en la opción donde estaba.
    pub fn al_principal(&mut self) {
        if self.pagina != Pagina::Principal {
            self.pagina = Pagina::Principal;
            self.sel = self.sel_principal;
            self.desde_principal = false;
        }
    }

    /// Aplica una tecla; devuelve la acción elegida (con `Aceptar`, o ← → en el volumen y la
    /// nitidez).
    pub fn tecla(&mut self, t: TeclaMenu, filas: &[Fila]) -> Option<Accion> {
        match t {
            TeclaMenu::Alternar if self.abierto => self.cerrar(),
            TeclaMenu::Alternar => self.abierto = true,
            _ if !self.abierto => {}
            TeclaMenu::Arriba => self.mover_en_vertical(filas, false),
            TeclaMenu::Abajo => self.mover_en_vertical(filas, true),
            TeclaMenu::Cerrar
                if matches!(self.pagina, Pagina::Mas | Pagina::Informe)
                    || (self.pagina == Pagina::Clip && self.desde_principal) =>
            {
                self.al_principal()
            }
            TeclaMenu::Cerrar => self.cerrar(),
            TeclaMenu::Aceptar => return filas.get(self.sel).map(|f| al_elegir(f.accion)),
            TeclaMenu::Izquierda | TeclaMenu::Derecha => {
                let mas = t == TeclaMenu::Derecha;
                match filas.get(self.sel).map(|f| f.accion) {
                    Some(Accion::Sonido) if mas => return Some(Accion::VolumenMas),
                    Some(Accion::Sonido) => return Some(Accion::VolumenMenos),
                    Some(Accion::Nitidez) if mas => return Some(Accion::NitidezMas),
                    Some(Accion::Nitidez) => return Some(Accion::NitidezMenos),
                    _ => self.mover_al_lado(filas, mas),
                }
            }
        }
        None
    }

    /// Extra: a la línea de arriba o de abajo (dando la vuelta), a la opción que más se le
    /// superpone en horizontal (si empatan, la de la izquierda; así se vuelve a donde se
    /// estaba); si ninguna, a la más cercana.
    fn mover_en_vertical(&mut self, filas: &[Fila], abajo: bool) {
        let lineas = lineas(filas);
        let n = lineas.len();
        if n == 0 {
            return;
        }
        let (l, c) = posicion(&lineas, self.sel);
        let (a0, a1) = tramos(filas, &lineas[l])[c];
        let destino = if abajo { (l + 1) % n } else { (l + n - 1) % n };
        // Sin superponerse, cuenta la cercanía; si se superponen, solo cuánto (así, en un
        // empate, gana la primera: la de la izquierda).
        let puntaje = |(b0, b1): (f32, f32)| {
            let encima = (a1.min(b1) - a0.max(b0)).max(0.0);
            let lejos = ((a0 + a1) / 2.0 - (b0 + b1) / 2.0).abs();
            (encima, if encima > 0.0 { 0.0 } else { -lejos })
        };
        let mut mejor = 0;
        let mut mejor_p = (f32::MIN, f32::MIN);
        for (k, tr) in tramos(filas, &lineas[destino]).into_iter().enumerate() {
            let p = puntaje(tr);
            if p.0 > mejor_p.0 + 1e-4 || ((p.0 - mejor_p.0).abs() <= 1e-4 && p.1 > mejor_p.1 + 1e-4)
            {
                mejor = k;
                mejor_p = p;
            }
        }
        self.sel = lineas[destino][mejor];
    }

    /// Extra: a la opción de al lado en la misma línea (sin dar la vuelta).
    fn mover_al_lado(&mut self, filas: &[Fila], derecha: bool) {
        let lineas = lineas(filas);
        if lineas.is_empty() {
            return;
        }
        let (l, c) = posicion(&lineas, self.sel);
        let otra = if derecha { c.checked_add(1) } else { c.checked_sub(1) };
        if let Some(&i) = otra.and_then(|c| lineas[l].get(c)) {
            self.sel = i;
        }
    }
}

/// Extra: las líneas de la cuadrícula, con los índices de las opciones que van una al lado de
/// otra: los mosaicos juntos, los chips de dos en dos y «Más ajustes» con «Salir». En una
/// lista, cada fila es una línea.
pub fn lineas(filas: &[Fila]) -> Vec<Vec<usize>> {
    let mut v: Vec<Vec<usize>> = Vec::new();
    let mut previa = None;
    for (i, f) in filas.iter().enumerate() {
        let junta = match (previa, f.forma) {
            (Some(Forma::Mosaico), Forma::Mosaico) | (Some(Forma::Abajo), Forma::Abajo) => true,
            (Some(Forma::Chip), Forma::Chip) => v.last().is_some_and(|l| l.len() < 2),
            _ => false,
        };
        match v.last_mut() {
            Some(l) if junta => l.push(i),
            _ => v.push(vec![i]),
        }
        previa = Some(f.forma);
    }
    v
}

/// Extra: línea y columna de la opción `sel` (la primera si ya no está).
fn posicion(lineas: &[Vec<usize>], sel: usize) -> (usize, usize) {
    lineas
        .iter()
        .enumerate()
        .find_map(|(l, ln)| ln.iter().position(|&i| i == sel).map(|c| (l, c)))
        .unwrap_or((0, 0))
}

/// Extra: anchos de las opciones de una línea de `k` con forma `forma`, en un ancho `interior`
/// (los mismos para dibujar y para moverse con las flechas).
fn anchos_linea(forma: Forma, k: usize, interior: f32) -> Vec<f32> {
    if forma == Forma::Abajo && k == 2 {
        return vec![interior - HUECO_C - ANCHO_SALIR, ANCHO_SALIR];
    }
    let k = k.max(1);
    vec![(interior - HUECO_C * (k - 1) as f32) / k as f32; k]
}

/// Extra: de dónde a dónde va cada opción de la línea, de 0 (izquierda) a 1 (derecha).
fn tramos(filas: &[Fila], linea: &[usize]) -> Vec<(f32, f32)> {
    let forma = linea.first().map_or(Forma::Lista, |&i| filas[i].forma);
    let interior = ANCHO_C - 2.0 * RELLENO_C;
    let mut x = 0.0;
    anchos_linea(forma, linea.len(), interior)
        .into_iter()
        .map(|w| {
            let t = (x / interior, (x + w) / interior);
            x += w + HUECO_C;
            t
        })
        .collect()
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

    /// Extra: si se pisa con `otro` (para no dibujar debajo del menú movido).
    pub fn se_cruza(&self, otro: &Rect) -> bool {
        self.x < otro.x + otro.w
            && otro.x < self.x + self.w
            && self.y < otro.y + otro.h
            && otro.y < self.y + self.h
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
/// Extra: ancho del panel en cuadrícula (página principal), su relleno a los lados y el hueco
/// entre opciones de una misma línea.
const ANCHO_C: f32 = 800.0;
const RELLENO_C: f32 = 24.0;
const HUECO_C: f32 = 10.0;
/// Extra: hueco entre secciones (mosaicos, volumen, chips…) y entre líneas de chips.
const ENTRE_SECCIONES: f32 = 14.0;
const ENTRE_CHIPS: f32 = 8.0;
/// Extra: ancho del botón «Salir» (al lado de «Más ajustes»).
const ANCHO_SALIR: f32 = 270.0;
/// Extra: dónde empiezan los botones de los niveles dentro de su fila (antes va el nombre).
const NIVELES_X: f32 = 300.0;

/// Extra: alto de una línea de opciones con esta forma.
fn alto_forma(f: Forma) -> f32 {
    match f {
        Forma::Lista => ALTO_FILA,
        Forma::Mosaico => 156.0,
        Forma::Barra | Forma::Niveles => 60.0,
        Forma::Chip | Forma::Abajo => 56.0,
    }
}

/// Extra: hueco entre dos líneas seguidas.
fn hueco_entre(a: Forma, b: Forma) -> f32 {
    match (a, b) {
        (Forma::Lista, Forma::Lista) => 0.0,
        (Forma::Chip, Forma::Chip) => ENTRE_CHIPS,
        _ => ENTRE_SECCIONES,
    }
}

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

/// Extra: dónde va el panel del menú, como fracción del espacio libre a lo ancho y a lo alto (0 =
/// pegado a la izquierda o arriba, 1 = a la derecha o abajo). `None`: donde siempre (a la
/// izquierda, centrado en alto). Al ser una fracción, sigue en su sitio aunque la ventana cambie
/// de tamaño o pase a pantalla completa.
pub type Posicion = Option<(f32, f32)>;

/// Extra: lo que mueve el panel cada Ctrl + flecha (unidades de referencia).
pub const PASO_MOVER: f32 = 48.0;

/// Geometría del menú para un área de `ancho`×`alto` en unidades de referencia: en lista (como
/// siempre) o, si alguna opción tiene otra [`Forma`], en cuadrícula. Extra: en `pos` si se movió.
pub fn disponer(ancho: f32, alto: f32, filas: &[Fila], pos: Posicion) -> Disposicion {
    let rejilla = filas.iter().any(|f| f.forma != Forma::Lista);
    let (ancho_panel, a_los_lados) = if rejilla {
        (ANCHO_C, RELLENO_C)
    } else {
        (ANCHO_PANEL, 12.0)
    };
    let interior = ancho_panel - 2.0 * a_los_lados;
    let lineas = lineas(filas);
    let forma_de = |l: &Vec<usize>| filas[l[0]].forma;
    let mut cuerpo = 0.0;
    for (k, l) in lineas.iter().enumerate() {
        if k > 0 {
            cuerpo += hueco_entre(forma_de(&lineas[k - 1]), forma_de(l));
        }
        cuerpo += alto_forma(forma_de(l));
    }
    let h = ALTO_TITULO + cuerpo + ALTO_PIE + 16.0;
    let (x, y) = match pos {
        // Extra: donde lo dejaron (arrastrado o con Ctrl + flechas), dentro de la ventana.
        Some((fx, fy)) => (
            fx.clamp(0.0, 1.0) * (ancho - ancho_panel).max(0.0),
            fy.clamp(0.0, 1.0) * (alto - h).max(0.0),
        ),
        None => (
            MARGEN.min((ancho - ancho_panel).max(0.0) / 2.0),
            // Centrado, con 8 de margen arriba si sobra sitio; si no, el margen se achica para
            // que el panel no se salga por abajo.
            ((alto - h) / 2.0).max(8.0f32.min(alto - h)).max(0.0),
        ),
    };
    let panel = Rect {
        x,
        y,
        w: ancho_panel,
        h,
    };
    // El título deja sitio al botón ✕ (el texto «privado» va alineado a su derecha).
    let titulo = Rect {
        x: x + 28.0,
        y,
        w: ancho_panel - 56.0 - LADO_CERRAR - 8.0,
        h: ALTO_TITULO,
    };
    let cerrar = Rect {
        x: x + ancho_panel - 16.0 - LADO_CERRAR,
        y: y + (ALTO_TITULO - LADO_CERRAR) / 2.0,
        w: LADO_CERRAR,
        h: LADO_CERRAR,
    };
    let mut rects = vec![Rect::default(); filas.len()];
    let mut arriba = y + ALTO_TITULO;
    for (k, l) in lineas.iter().enumerate() {
        let forma = forma_de(l);
        if k > 0 {
            arriba += hueco_entre(forma_de(&lineas[k - 1]), forma);
        }
        // En la lista, cada fila deja 4 de aire debajo (como siempre).
        let alto_rect = if forma == Forma::Lista {
            ALTO_FILA - 4.0
        } else {
            alto_forma(forma)
        };
        let mut izquierda = x + a_los_lados;
        for (&i, w) in l.iter().zip(anchos_linea(forma, l.len(), interior)) {
            rects[i] = Rect {
                x: izquierda,
                y: arriba,
                w,
                h: alto_rect,
            };
            izquierda += w + HUECO_C;
        }
        arriba += alto_forma(forma);
    }
    let pie = Rect {
        x: x + 28.0,
        y: arriba + 8.0,
        w: ancho_panel - 56.0,
        h: ALTO_PIE,
    };
    Disposicion {
        panel,
        titulo,
        cerrar,
        filas: rects,
        pie,
    }
}

/// Extra: los botones de los niveles (la nitidez) dentro de su fila `r`.
pub fn segmentos(r: Rect, n: usize) -> Vec<Rect> {
    if n == 0 {
        return Vec::new();
    }
    let x = r.x + NIVELES_X;
    let w_total = (r.w - NIVELES_X - 10.0).max(40.0);
    let w = (w_total - 6.0 * (n - 1) as f32) / n as f32;
    (0..n)
        .map(|k| Rect {
            x: x + k as f32 * (w + 6.0),
            y: r.y + 10.0,
            w,
            h: r.h - 20.0,
        })
        .collect()
}

/// Qué hay bajo el ratón en el menú abierto (coordenadas de la ventana en píxeles reales).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BajoRaton {
    Fila(usize),
    /// Extra: en el botón de un nivel (fila, nivel).
    Nivel(usize, u8),
    Cerrar,
    /// Dentro del panel, pero en el título, el pie o un hueco.
    Panel,
    Fuera,
}

pub fn bajo_raton(
    ancho: f32,
    alto: f32,
    filas: &[Fila],
    pos: Posicion,
    x: f32,
    y: f32,
) -> BajoRaton {
    let e = escala(ancho, alto);
    let d = disponer(ancho / e, alto / e, filas, pos);
    let (x, y) = (x / e, y / e);
    if d.cerrar.contiene(x, y) {
        BajoRaton::Cerrar
    } else if let Some(i) = d.filas.iter().position(|r| r.contiene(x, y)) {
        segmentos(d.filas[i], filas[i].niveles.len())
            .iter()
            .position(|s| s.contiene(x, y))
            .map_or(BajoRaton::Fila(i), |k| BajoRaton::Nivel(i, k as u8))
    } else if d.panel.contiene(x, y) {
        BajoRaton::Panel
    } else {
        BajoRaton::Fuera
    }
}

/// Extra: lo que hace elegir una opción del menú (Enter o clic). Casi siempre su acción; en la
/// fluidez, rotar el motor (F6, fuera del menú, sigue encendiendo FRC o apagando).
pub fn al_elegir(a: Accion) -> Accion {
    match a {
        Accion::Fluidez => Accion::FluidezMas,
        a => a,
    }
}

/// Opción bajo el ratón (coordenadas de la ventana en píxeles reales).
pub fn fila_en(
    ancho: f32,
    alto: f32,
    filas: &[Fila],
    pos: Posicion,
    x: f32,
    y: f32,
) -> Option<usize> {
    match bajo_raton(ancho, alto, filas, pos, x, y) {
        BajoRaton::Fila(i) | BajoRaton::Nivel(i, _) => Some(i),
        _ => None,
    }
}

/// Extra: la posición del panel movido `(dx, dy)` píxeles reales desde `desde` (arrastrándolo con
/// el ratón), sin salirse de la ventana de `ancho`×`alto` píxeles.
pub fn mover(
    ancho: f32,
    alto: f32,
    filas: &[Fila],
    desde: Posicion,
    dx: f32,
    dy: f32,
) -> Posicion {
    let e = escala(ancho, alto);
    let (w, h) = (ancho / e, alto / e);
    let p = disponer(w, h, filas, desde).panel;
    let fraccion = |inicio: f32, delta: f32, libre: f32| {
        if libre > 0.0 {
            ((inicio + delta / e) / libre).clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    Some((
        fraccion(p.x, dx, (w - p.w).max(0.0)),
        fraccion(p.y, dy, (h - p.h).max(0.0)),
    ))
}

/// Extra: Ctrl + flecha: el panel un paso ([`PASO_MOVER`]) en la dirección `(dx, dy)` (−1, 0 o 1).
pub fn empujar(ancho: f32, alto: f32, filas: &[Fila], pos: Posicion, dx: f32, dy: f32) -> Posicion {
    let e = escala(ancho, alto);
    mover(ancho, alto, filas, pos, dx * PASO_MOVER * e, dy * PASO_MOVER * e)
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
pub fn barra_en(
    ancho: f32,
    alto: f32,
    filas: &[Fila],
    pos: Posicion,
    x: f32,
    y: f32,
) -> Option<(usize, u32)> {
    let e = escala(ancho, alto);
    let d = disponer(ancho / e, alto / e, filas, pos);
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
pub fn arrastrar_barra(
    ancho: f32,
    alto: f32,
    filas: &[Fila],
    pos: Posicion,
    i: usize,
    x: f32,
) -> Option<u32> {
    let e = escala(ancho, alto);
    let d = disponer(ancho / e, alto / e, filas, pos);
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
            nitidez_nivel: 2,
            fluidez: "Apagada".into(),
            afmf: None,
            rtx_vsr: "Apagada".into(),
            rtx_hdr: "Apagada".into(),
            fsr: "Apagada".into(),
            xess: false,
            nvidia: true,
            silencio: false,
            volumen: 100,
            estadisticas: false,
            completa: true,
            informe: None,
            hdr: "Automático".into(),
        }
    }

    /// Extra: con una AMD (fluidez, AFMF y FSR) y el control de la PC, el menú cabe en 1080p.
    #[test]
    fn el_menu_de_amd_cabe_en_1080p() {
        let mut d = datos();
        d.nvidia = false;
        d.afmf = Some("Como en Adrenalin".into());
        let f = filas(&d);
        let p = disponer(1920.0, ALTO_REF, &f, None).panel;
        assert!(p.y >= 0.0 && p.y + p.h <= ALTO_REF, "{} opciones: {p:?}", f.len());
        // Con sitio de sobra, sigue centrado.
        let p = disponer(1920.0, ALTO_REF, &filas_clip(), None).panel;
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

    /// Extra: con una GPU que no es NVIDIA, Enter (o un clic) en el botón de la fluidez rota el
    /// motor (Apagada → AMF FRC → IA, AMD FSR Frame Generation 4); ← → solo mueven, porque AFMF
    /// está al lado. F6 sigue siendo `Fluidez` (enciende FRC o apaga). Sin fila nueva: el menú
    /// sigue cabiendo en 1080p.
    #[test]
    fn fluidez_elige_motor_con_enter() {
        let mut d = Datos {
            nvidia: false,
            ..datos()
        };
        d.afmf = Some("Como en Adrenalin".into());
        let f = filas(&d);
        let mut m = Menu::default();
        m.tecla(TeclaMenu::Alternar, &f);
        m.sel = f.iter().position(|x| x.accion == Accion::Fluidez).unwrap();
        assert_eq!(m.tecla(TeclaMenu::Aceptar, &f), Some(Accion::FluidezMas));
        assert_eq!(al_elegir(Accion::Captura), Accion::Captura);
        assert_eq!(m.tecla(TeclaMenu::Derecha, &f), None, "solo se mueve");
        assert_eq!(f[m.sel].accion, Accion::Afmf);
        let p = disponer(1920.0, ALTO_REF, &f, None).panel;
        assert!(p.y >= 0.0 && p.y + p.h <= ALTO_REF, "{} opciones no caben", f.len());
    }

    /// Extra: el panel se arrastra (o se empuja con Ctrl + flechas) sin salirse de la ventana, se
    /// mueve entero y el ratón sigue acertando las opciones donde quedó.
    #[test]
    fn menu_se_mueve() {
        let f = filas(&datos());
        let (w, h) = (1920.0, 1080.0);
        let antes = disponer(w, h, &f, None);
        // Muy a la derecha y abajo: queda pegado a la esquina.
        let pos = mover(w, h, &f, None, 5000.0, 5000.0);
        assert_eq!(pos, Some((1.0, 1.0)));
        let d = disponer(w, h, &f, pos);
        assert!((d.panel.x + d.panel.w - w).abs() < 0.01);
        assert!((d.panel.y + d.panel.h - h).abs() < 0.01);
        // Todo se movió junto: las opciones, el ✕ y el pie.
        let (dx, dy) = (d.panel.x - antes.panel.x, d.panel.y - antes.panel.y);
        for (a, b) in antes.filas.iter().zip(&d.filas) {
            assert!((b.x - a.x - dx).abs() < 0.01 && (b.y - a.y - dy).abs() < 0.01);
        }
        assert!((d.cerrar.x - antes.cerrar.x - dx).abs() < 0.01);
        assert!((d.pie.y - antes.pie.y - dy).abs() < 0.01);
        let r = d.filas[0];
        assert_eq!(fila_en(w, h, &f, pos, r.x + 5.0, r.y + 5.0), Some(0));
        assert_eq!(bajo_raton(w, h, &f, pos, d.titulo.x + 5.0, d.titulo.y + 5.0), BajoRaton::Panel);
        // Arrastrar poco: se mueve eso mismo.
        let p = disponer(w, h, &f, mover(w, h, &f, None, 100.0, -50.0)).panel;
        assert!((p.x - antes.panel.x - 100.0).abs() < 0.01);
        assert!((p.y - antes.panel.y + 50.0).abs() < 0.01);
        // Ctrl + ←: un paso a la izquierda.
        let p2 = disponer(w, h, &f, empujar(w, h, &f, pos, -1.0, 0.0)).panel;
        assert!((d.panel.x - p2.x - PASO_MOVER).abs() < 0.01);
        // Con otra ventana (más ancha, o más chica) sigue en la esquina.
        let ancha = disponer(2400.0, h, &f, pos).panel;
        assert!((ancha.x + ancha.w - 2400.0).abs() < 0.01);
        let e = escala(1280.0, 720.0);
        let chica = disponer(1280.0 / e, 720.0 / e, &f, pos).panel;
        assert!((chica.x + chica.w - 1280.0 / e).abs() < 0.01);
        assert!(chica.y >= 0.0);
        // Arriba a la derecha pisa las estadísticas (F4), que entonces no se dibujan; donde
        // siempre, no.
        let stats = Rect { x: 1500.0, y: 24.0, w: 396.0, h: 140.0 };
        let arriba = disponer(w, h, &f, Some((1.0, 0.0))).panel;
        assert!(arriba.se_cruza(&stats) && stats.se_cruza(&arriba));
        assert!(!antes.panel.se_cruza(&stats));
    }

    /// Extra: en la cuadrícula, ↑ ↓ cambian de línea (a la opción más cercana) y ← → van a la de
    /// al lado, salvo en el volumen y la nitidez, que los ajustan.

    #[test]
    fn navega_y_elige() {
        let f = filas(&datos());
        let accion = |m: &Menu| f[m.sel].accion;
        let mut m = Menu::default();
        assert_eq!(m.tecla(TeclaMenu::Abajo, &f), None);
        assert_eq!(m.sel, 0, "cerrado no se mueve");
        m.tecla(TeclaMenu::Alternar, &f);
        assert!(m.abierto);
        assert_eq!(accion(&m), Accion::Clip);
        m.tecla(TeclaMenu::Arriba, &f);
        assert_eq!(accion(&m), Accion::Mas, "da la vuelta, a la de abajo a la izquierda");
        m.tecla(TeclaMenu::Abajo, &f);
        assert_eq!(accion(&m), Accion::Clip);
        assert_eq!(m.tecla(TeclaMenu::Derecha, &f), None, "solo se mueve");
        assert_eq!(accion(&m), Accion::Captura);
        assert_eq!(m.tecla(TeclaMenu::Aceptar, &f), Some(Accion::Captura));
        m.tecla(TeclaMenu::Derecha, &f);
        m.tecla(TeclaMenu::Derecha, &f);
        m.tecla(TeclaMenu::Derecha, &f);
        assert_eq!(accion(&m), Accion::Directo, "sin dar la vuelta");
        m.tecla(TeclaMenu::Izquierda, &f);
        assert_eq!(accion(&m), Accion::Grabar);
        // Abajo: el volumen (a todo lo ancho); ← → lo ajustan y no se mueven.
        m.tecla(TeclaMenu::Abajo, &f);
        assert_eq!(accion(&m), Accion::Sonido);
        assert_eq!(m.tecla(TeclaMenu::Derecha, &f), Some(Accion::VolumenMas));
        assert_eq!(
            m.tecla(TeclaMenu::Izquierda, &f),
            Some(Accion::VolumenMenos)
        );
        assert_eq!(accion(&m), Accion::Sonido);
        assert_eq!(
            m.tecla(TeclaMenu::Aceptar, &f),
            Some(Accion::Sonido),
            "A silencia"
        );
        // Desde el volumen (a lo ancho) se va a la primera de la línea.
        m.tecla(TeclaMenu::Arriba, &f);
        assert_eq!(accion(&m), Accion::Clip);
        m.tecla(TeclaMenu::Abajo, &f);
        m.tecla(TeclaMenu::Abajo, &f);
        assert_eq!(accion(&m), Accion::RtxVsr, "NVIDIA: los chips de RTX Video");
        m.tecla(TeclaMenu::Derecha, &f);
        assert_eq!(accion(&m), Accion::RtxHdr);
        m.tecla(TeclaMenu::Abajo, &f);
        assert_eq!(accion(&m), Accion::PantallaCompleta, "la de abajo a la derecha");
        // La nitidez: ← → cambian de nivel.
        m.sel = f.iter().position(|x| x.accion == Accion::Nitidez).unwrap();
        assert_eq!(m.tecla(TeclaMenu::Derecha, &f), Some(Accion::NitidezMas));
        assert_eq!(
            m.tecla(TeclaMenu::Izquierda, &f),
            Some(Accion::NitidezMenos)
        );
        assert_eq!(m.tecla(TeclaMenu::Aceptar, &f), Some(Accion::Nitidez));
        // Abajo de la nitidez, «Más ajustes» (el ancho), no «Salir».
        m.tecla(TeclaMenu::Abajo, &f);
        assert_eq!(accion(&m), Accion::Mas);
        m.tecla(TeclaMenu::Derecha, &f);
        assert_eq!(accion(&m), Accion::Salir);
        m.tecla(TeclaMenu::Cerrar, &f);
        assert!(!m.abierto);
        assert_eq!(m.tecla(TeclaMenu::Aceptar, &f), None);
    }

    /// Extra: «Más ajustes» abre su página en la primera opción; B o «Volver» regresan a donde
    /// se estaba, Tab cierra todo.
    #[test]
    fn mas_ajustes_y_volver() {
        let d = datos();
        let principal = filas(&d);
        let mut m = Menu::default();
        m.tecla(TeclaMenu::Alternar, &principal);
        let i = principal
            .iter()
            .position(|f| f.accion == Accion::Mas)
            .unwrap();
        m.sel = i;
        assert_eq!(m.tecla(TeclaMenu::Aceptar, &principal), Some(Accion::Mas));
        m.abrir_mas();
        assert_eq!(m.pagina, Pagina::Mas);
        let mas = filas_de(m.pagina, &d);
        assert_eq!(mas[0].accion, Accion::Volver);
        assert_eq!(mas[0].texto, t!("welcome.back"));
        assert_ne!(mas[0].texto, "welcome.back", "texto traducido, no la clave");
        assert_eq!(mas[m.sel].accion, Accion::Grabaciones);
        assert!(mas.iter().all(|f| f.forma == Forma::Lista));
        assert_eq!(
            mas.iter().map(|f| f.accion).collect::<Vec<_>>(),
            [
                Accion::Volver,
                Accion::Grabaciones,
                Accion::Colores,
                Accion::Hdr,
                Accion::Mando,
                Accion::Informe,
                Accion::Ayuda
            ]
        );
        // Extra: sin texto (Linux), sin fila de HDR.
        let sin_hdr = Datos {
            hdr: String::new(),
            ..datos()
        };
        assert!(!filas_de(Pagina::Mas, &sin_hdr).iter().any(|f| f.accion == Accion::Hdr));
        // Extra: la página del informe de rendimiento: 3, 5 y 10 min, en 5; B vuelve.
        m.abrir_informe();
        assert_eq!(m.pagina, Pagina::Informe);
        let inf = filas_de(m.pagina, &d);
        assert_eq!(
            inf.iter().map(|f| f.accion).collect::<Vec<_>>(),
            [
                Accion::InformeDe(3),
                Accion::InformeDe(5),
                Accion::InformeDe(10)
            ]
        );
        assert_eq!(inf[m.sel].accion, Accion::InformeDe(5));
        assert_eq!(inf[1].texto, t!("informe.durante", n = 5));
        assert_eq!(titulo(Pagina::Informe), t!("informe.titulo"));
        assert_eq!(m.tecla(TeclaMenu::Aceptar, &inf), Some(Accion::InformeDe(5)));
        m.tecla(TeclaMenu::Cerrar, &inf);
        assert!(m.abierto && m.pagina == Pagina::Principal && m.sel == i);
        m.abrir_mas();
        // En lista, ↑ ↓ van de una en una.
        m.tecla(TeclaMenu::Abajo, &mas);
        assert_eq!(mas[m.sel].accion, Accion::Colores);
        m.tecla(TeclaMenu::Cerrar, &mas);
        assert!(m.abierto && m.pagina == Pagina::Principal && m.sel == i);
        // «Volver» (desde la app) hace lo mismo; Tab cierra del todo.
        m.abrir_mas();
        m.al_principal();
        assert!(m.abierto && m.pagina == Pagina::Principal && m.sel == i);
        m.abrir_mas();
        m.tecla(TeclaMenu::Alternar, &mas);
        assert!(!m.abierto && m.pagina == Pagina::Principal);
        // F9 desde «Más ajustes»: B vuelve al menú, no lo cierra.
        m.tecla(TeclaMenu::Alternar, &principal);
        m.sel = i;
        m.abrir_mas();
        m.abrir_clip();
        m.tecla(TeclaMenu::Cerrar, &filas_clip());
        assert!(m.abierto && m.pagina == Pagina::Principal && m.sel == i);
        assert_eq!(titulo(Pagina::Mas), t!("capture.menu.mas"));
        assert_eq!(pie(Pagina::Mas), t!("capture.menu.pie"));
    }

    /// Extra: la cuadrícula: mosaicos en una línea, el volumen y la nitidez a lo ancho, chips de
    /// dos en dos, «Más ajustes» más ancho que «Salir»; nada se pisa ni sale del panel.
    #[test]
    fn la_cuadricula() {
        let mut d = datos();
        d.nvidia = false;
        d.afmf = Some("Encendido".into());
        let f = filas(&d);
        let l = lineas(&f);
        let formas: Vec<(Forma, usize)> = l.iter().map(|x| (f[x[0]].forma, x.len())).collect();
        assert_eq!(
            formas,
            [
                (Forma::Mosaico, 4),
                (Forma::Barra, 1),
                (Forma::Chip, 2),
                (Forma::Chip, 2),
                (Forma::Chip, 2),
                (Forma::Chip, 1),
                (Forma::Niveles, 1),
                (Forma::Abajo, 2),
            ]
        );
        let dsp = disponer(1920.0, 1080.0, &f, None);
        let p = dsp.panel;
        assert!(p.y >= 0.0 && p.y + p.h <= 1080.0);
        for (i, r) in dsp.filas.iter().enumerate() {
            assert!(r.w > 100.0 && r.h > 40.0, "{i}: {r:?}");
            assert!(
                r.x >= p.x && r.x + r.w <= p.x + p.w && r.y >= p.y + 60.0,
                "{i} fuera del panel: {r:?}"
            );
            assert!(r.y + r.h <= dsp.pie.y, "{i} pisa el pie");
            for (k, o) in dsp.filas.iter().enumerate().skip(i + 1) {
                let toca = r.x < o.x + o.w && o.x < r.x + r.w && r.y < o.y + o.h && o.y < r.y + r.h;
                assert!(!toca, "{i} pisa a {k}");
            }
        }
        let r = |a: Accion| dsp.filas[f.iter().position(|x| x.accion == a).unwrap()];
        assert_eq!(r(Accion::Clip).y, r(Accion::Directo).y);
        assert!(r(Accion::Mas).w > r(Accion::Salir).w * 1.5);
        assert!((r(Accion::Sonido).w - r(Accion::Nitidez).w).abs() < 0.01);
        assert!((r(Accion::Fluidez).w - r(Accion::Afmf).w).abs() < 0.01);
        // La línea con un solo chip ocupa todo el ancho.
        assert!((r(Accion::Limpio).w - r(Accion::Sonido).w).abs() < 0.01);
        // Los botones de la nitidez: un clic en cada uno es su nivel.
        let i = f.iter().position(|x| x.accion == Accion::Nitidez).unwrap();
        assert_eq!(f[i].niveles.len(), 4);
        assert_eq!(f[i].nivel, 2);
        let segs = segmentos(dsp.filas[i], 4);
        for (k, s) in segs.iter().enumerate() {
            let (x, y) = (s.x + s.w / 2.0, s.y + s.h / 2.0);
            assert_eq!(bajo_raton(1920.0, 1080.0, &f, None, x, y), BajoRaton::Nivel(i, k as u8));
            assert_eq!(fila_en(1920.0, 1080.0, &f, None, x, y), Some(i));
            assert!(s.x + s.w <= dsp.filas[i].x + dsp.filas[i].w);
        }
        // En el nombre de la nitidez, la fila (un clic cambia de nivel, como F5).
        let n = dsp.filas[i];
        assert_eq!(
            bajo_raton(1920.0, 1080.0, &f, None, n.x + 40.0, n.y + 20.0),
            BajoRaton::Fila(i)
        );
        // Entre dos mosaicos, el panel.
        let (a, b) = (r(Accion::Clip), r(Accion::Captura));
        assert_eq!(
            bajo_raton(1920.0, 1080.0, &f, None, (a.x + a.w + b.x) / 2.0, a.y + 20.0),
            BajoRaton::Panel
        );
    }

    #[test]
    fn valores_legibles() {
        let mut d = datos();
        let f = filas(&d);
        let valor = |f: &[Fila], a: Accion| f.iter().find(|x| x.accion == a).unwrap().valor.clone();
        assert_eq!(valor(&f, Accion::Grabar), t!("capture.menu.grabando"));
        assert_eq!(
            valor(&filas_mas(&d), Accion::Mando),
            t!("capture.menu.mando_conectado")
        );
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
        assert_eq!(
            valor(&filas_mas(&d), Accion::Mando),
            t!("capture.menu.mando_esperando")
        );
        // Extra: con una consola sin Remote Play (PS3, Xbox…) no hay fila del control.
        let sin_rp = Datos {
            remote_play: false,
            ..d.clone()
        };
        assert!(!filas_mas(&sin_rp).iter().any(|x| x.accion == Accion::Mando));
        assert!(!filas(&d).iter().any(|x| x.accion == Accion::Mando));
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
        let f = filas(&d);
        let p = disponer(1920.0, 1080.0, &f, None).panel;
        assert!(p.y + p.h <= 1080.0, "{} opciones no caben", f.len());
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
            Accion::FluidezMas,
            Accion::FluidezMenos,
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
            Accion::NitidezNivel(1),
            Accion::Mas,
            Accion::Volver,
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
        let f = filas(&datos());
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1280.0, 720.0)] {
            let e = escala(w, h);
            let d = disponer(w / e, h / e, &f, None);
            // El ✕ está dentro del panel, en la franja del título, y no pisa el texto.
            assert!(d.cerrar.x + d.cerrar.w <= d.panel.x + d.panel.w);
            assert!(d.cerrar.y >= d.panel.y && d.cerrar.y + d.cerrar.h <= d.titulo.y + d.titulo.h);
            assert!(d.titulo.x + d.titulo.w <= d.cerrar.x);
            let centro = |r: Rect| ((r.x + r.w / 2.0) * e, (r.y + r.h / 2.0) * e);
            let (x, y) = centro(d.cerrar);
            assert_eq!(bajo_raton(w, h, &f, None, x, y), BajoRaton::Cerrar);
            let (x, y) = centro(d.filas[4]);
            assert_eq!(bajo_raton(w, h, &f, None, x, y), BajoRaton::Fila(4));
            assert_eq!(fila_en(w, h, &f, None, x, y), Some(4));
            let (x, y) = centro(d.pie);
            assert_eq!(bajo_raton(w, h, &f, None, x, y), BajoRaton::Panel);
            assert_eq!(bajo_raton(w, h, &f, None, w - 2.0, h - 2.0), BajoRaton::Fuera);
        }
    }

    #[test]
    fn el_raton_cae_en_su_fila() {
        let n = filas(&datos());
        // A 1080p la escala es 1.
        let d = disponer(1920.0, 1080.0, &n, None);
        let r = d.filas[2];
        assert_eq!(fila_en(1920.0, 1080.0, &n, None, r.x + 5.0, r.y + 5.0), Some(2));
        assert_eq!(fila_en(1920.0, 1080.0, &n, None, 1800.0, 540.0), None);
        // A 4K todo mide el doble.
        assert_eq!(
            fila_en(3840.0, 2160.0, &n, None, (r.x + 5.0) * 2.0, (r.y + 5.0) * 2.0),
            Some(2)
        );
        // En lista, la fila 2 empieza en y = panel.y + título + 2 filas.
        let c = filas_clip();
        let d = disponer(1920.0, 1080.0, &c, None);
        assert!((d.filas[2].y - (d.panel.y + ALTO_TITULO + 2.0 * ALTO_FILA)).abs() < 0.01);
        // Una ventana pequeña no deja el panel fuera.
        let p = disponer(800.0 / escala(800.0, 450.0), 1000.0, &n, None).panel;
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
            let d = disponer(w / e, h / e, &f, None);
            let r = d.filas[i];
            let b = barra(r);
            // Después del ícono y el nombre (64 + ~120), antes del valor y la tecla.
            assert!(b.x - r.x >= 200.0 && b.x + b.w <= r.x + r.w - 170.0, "{b:?}");
            let medio = (b.y + b.h / 2.0) * e;
            let en = |fr: f32| (b.x + b.w * fr) * e;
            assert_eq!(barra_en(w, h, &f, None, en(0.25), medio), Some((i, 25)));
            assert_eq!(barra_en(w, h, &f, None, en(1.0) + 6.0 * e, medio), Some((i, 100)));
            // En el nombre de la fila no es la barra (un clic ahí silencia).
            assert_eq!(barra_en(w, h, &f, None, (r.x + 80.0) * e, medio), None);
            // Otra fila, tampoco.
            let otra = d.filas[0];
            assert_eq!(barra_en(w, h, &f, None, en(0.5), (otra.y + 10.0) * e), None);
            // Arrastrando más allá de los extremos.
            assert_eq!(arrastrar_barra(w, h, &f, None, i, 0.0), Some(0));
            assert_eq!(arrastrar_barra(w, h, &f, None, i, w), Some(100));
            assert_eq!(arrastrar_barra(w, h, &f, None, i, en(0.5)), Some(50));
            assert_eq!(arrastrar_barra(w, h, &f, None, 99, en(0.5)), None);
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
        let n = filas(&d);
        let p = disponer(1920.0, 1080.0, &n, None).panel;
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
        let p = disponer(700.0, 1080.0, &n, None).panel;
        let a = sitio_aviso(700.0, 1080.0, Some(p), 300.0, false);
        assert!((a.x + a.w / 2.0 - 350.0).abs() < 0.01);
    }
}
