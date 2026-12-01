// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Extra: menú rápido del stream de Juego remoto (H, botón ⚙ o Select + RB en el control).
//!
//! Sustituye al panel de botones sueltos que había en `hud.rs`. Va por filas agrupadas
//! (consola, sonido, imagen, clips y directo, sesión) con ícono, valor y atajo, como el menú
//! rápido del visor de la capturadora (`chiaki_captura::menu`) y el menú del stream de
//! chiaki-ng.
//!
//! * La lógica (qué filas hay, en qué estado y la navegación) es pura y tiene pruebas; la
//!   vista solo la pinta.
//! * Teclado: ↑↓ o Tab/Mayús+Tab eligen, ←→ cambian la escala, Enter o Espacio usan, Inicio
//!   y Fin saltan al principio y al final, Esc cierra. Control: cruceta, ✕ usa, ○ cierra.
//!   Ratón: clic en la fila. Con el menú abierto la consola no recibe esas teclas.
//! * La fila elegida es el foco visible: borde de acento, como el foco de los botones.
//! * Solo usa lo que ya existe: la sesión activa (micrófono, reposo, imagen nueva, botones
//!   del control), el sink de GPU (escala, fluidez y superresolución AMD, RTX Video), los
//!   ajustes y `crate::plus` (clip, grabación, directo, modo streamer).
//! * Lo que no se puede usar ahora (sin consola, con otra GPU) sale gris con el motivo; lo
//!   que corta el juego (reposo) o sale al aire (directo) pide presionar otra vez.
//! * Extra (extensiones, fase 3): los comandos de las extensiones van después de «Clips y
//!   directo», un grupo por extensión con su nombre en el título (ver `extensiones.rs`).

use std::borrow::Cow;
use std::time::{Duration, Instant};

use chiaki_core::controller::{
    BUTTON_CROSS, BUTTON_DPAD_DOWN, BUTTON_DPAD_LEFT, BUTTON_DPAD_RIGHT, BUTTON_DPAD_UP,
    BUTTON_MOON, BUTTON_PS, BUTTON_TOUCHPAD,
};
use chiaki_i18n::t;
use chiaki_render::gpu_sink::amd_sr::EstadoSr;
use chiaki_render::gpu_sink::fluidez::EstadoFluidez;
use chiaki_render::gpu_sink::rtx::EstadoRtx;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, App, ClickEvent, InteractiveElement as _, IntoElement, ParentElement as _,
    ScrollHandle, StatefulInteractiveElement as _, Styled, Window,
};

use crate::icons::{self, paths};
use crate::theme;

use super::extensiones::ComandoExt;
use super::state::{Stage, StreamSnapshot, StreamUiState, ZoomMode};

/// Tiempo para presionar otra vez lo que pide confirmación (reposo, directo).
pub const CONFIRMAR: Duration = Duration::from_secs(5);
/// La segunda pulsación no cuenta antes de esto: un doble clic o una tecla sostenida no
/// confirman solos (hay que ver el «Presiona otra vez» y volver a presionar).
pub const CONFIRMAR_MIN: Duration = Duration::from_millis(400);

// ---------------------------------------------------------------------------
// Filas (lógica pura)
// ---------------------------------------------------------------------------

/// Grupos del menú, en el orden en que salen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grupo {
    Consola,
    Sonido,
    Imagen,
    Clips,
    /// Extra: los comandos de una extensión (la clave de la extensión); el título lleva su
    /// nombre ([`Fila::extension`]).
    Extension(u64),
    Sesion,
}

impl Grupo {
    /// El título de un grupo de la app (el de una extensión sale de [`titulo_de`]).
    pub fn titulo(self) -> &'static str {
        match self {
            Grupo::Consola => t!("stream.menu.group_console"),
            Grupo::Sonido => t!("stream.menu.group_sound"),
            Grupo::Imagen => t!("stream.menu.group_picture"),
            Grupo::Clips => t!("stream.menu.group_clips"),
            Grupo::Extension(_) => t!("stream.menu.group_extensions"),
            Grupo::Sesion => t!("stream.menu.group_session"),
        }
    }
}

/// El título del grupo de la fila `f` («Extensión · Nombre» en el de una extensión).
pub fn titulo_de(f: &Fila) -> String {
    match &f.extension {
        Some(nombre) => t!("stream.menu.group_extension", name = nombre),
        None => f.grupo.titulo().to_owned(),
    }
}

/// Todo lo que se puede hacer desde el menú.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accion {
    /// Botón PS del control (pulso corto, como con el control en la mano).
    BotonPs,
    /// Clic del panel táctil (pulso corto).
    PanelTactil,
    /// Extra: el mouse como stick: ← → o Enter cambian el perfil (apagado, a pie, conducir).
    Raton,
    Microfono,
    /// Ajustar / Zoom / Estirar (← → o Enter para la siguiente).
    Escala,
    PantallaCompleta,
    /// Fila de estadísticas arriba a la izquierda (`settings/show_stream_stats`).
    Estadisticas,
    /// Pide a la consola una imagen completa nueva (IDR) cuando se ve rota.
    RefrescarImagen,
    /// Fluidez AMD (F6): imágenes intermedias con AMF FRC.
    Fluidez,
    /// Superresolución AMD (VideoSR).
    SuperresAmd,
    /// NVIDIA RTX Video Super Resolution (F7).
    RtxVsr,
    /// NVIDIA RTX Video HDR (F8).
    RtxHdr,
    /// F9: guardar los últimos segundos (búfer de OBS).
    Clip,
    Grabar,
    /// Extra: informe de rendimiento: ← → eligen los minutos y Enter empieza (o, si ya se
    /// mide, lo para y lo guarda).
    Informe,
    /// Empieza o para el directo (pide presionar otra vez).
    Directo,
    Streamer,
    /// Pone la consola en reposo (pide presionar otra vez; termina el stream).
    Reposo,
    /// Abre la confirmación de siempre (Desconectar / Modo reposo / Cancelar).
    Desconectar,
    /// Extra: un comando de una extensión ([`ComandoExt::clave`]).
    Extension(u64),
}

/// Cómo se ve y se comporta una fila.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EstadoFila {
    /// Se usa y ya (botón PS, clip…).
    Comando,
    /// Interruptor encendido.
    Encendida,
    /// Interruptor apagado.
    Apagada,
    /// Encendida, pero ahora no hace efecto (el valor dice por qué).
    Aviso,
    /// Varias opciones: ← → las cambian.
    Opcion,
    /// Falta presionar otra vez para confirmar.
    Confirmar,
    /// No se puede usar ahora (sin consola, otra GPU…); el valor dice por qué.
    NoDisponible,
}

/// Una fila del menú.
#[derive(Clone, Debug, PartialEq)]
pub struct Fila {
    pub accion: Accion,
    pub grupo: Grupo,
    /// Ícono (ruta de [`crate::icons::paths`]).
    pub icono: &'static str,
    /// Los de la app son fijos; los de las extensiones, los de su manifiesto o sus traducciones.
    pub texto: Cow<'static, str>,
    pub valor: String,
    pub estado: EstadoFila,
    /// Atajo de teclado (se muestra aparte, en gris).
    pub tecla: &'static str,
    /// Corta el juego: texto en el color de peligro.
    pub peligro: bool,
    /// Extra: el nombre de la extensión de un comando suyo (para el título del grupo).
    pub extension: Option<String>,
}

/// Fabricante de la GPU en uso (decide qué filas de mejora de imagen salen).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fabricante {
    Nvidia,
    Amd,
    /// Extra: Intel (Arc o integrada): la superresolución de Intel en vez de RTX Video.
    Intel,
    #[default]
    Otro,
}

/// Lo que el menú necesita saber para armar sus filas.
#[derive(Clone, Debug, PartialEq)]
pub struct Datos {
    /// Hay una sesión con la consola (no en el modo de prueba).
    pub sesion: bool,
    /// Es una Xbox: todavía sin micrófono ni reposo (Remote Play de Xbox en pruebas).
    pub xbox: bool,
    pub mic: bool,
    pub zoom: ZoomMode,
    pub completa: bool,
    pub estadisticas: bool,
    pub fabricante: Fabricante,
    /// El video va por el sink de GPU (ahí actúan la fluidez, VideoSR y RTX Video).
    pub salida_gpu: bool,
    /// Ajuste `settings/amd_frc` y lo que hace el sink con él.
    pub fluidez: bool,
    pub fluidez_estado: EstadoFluidez,
    pub fluidez_fps: u32,
    /// Ajuste `settings/amd_vsr` y lo que hace el sink con él.
    pub amd_sr: bool,
    pub amd_sr_estado: EstadoSr,
    /// Ajustes `settings/nv_rtx_vsr` / `settings/nv_rtx_hdr` y lo que hace el sink. Con una
    /// Intel, `rtx_vsr` es `settings/intel_vsr`.
    pub rtx_vsr: bool,
    pub rtx_hdr: bool,
    pub rtx_estado: EstadoRtx,
    pub grabando: Option<bool>,
    /// Directo en marcha («En directo · 12:34», «Reconectando…»).
    pub directo: Option<String>,
    pub streamer: bool,
    /// Extra: informe de rendimiento en marcha («1:23 de 5:00»; `None` = no se mide) y los
    /// minutos elegidos para el próximo.
    pub informe: Option<String>,
    pub informe_min: u32,
    /// Extra: el perfil del mouse como stick.
    pub raton: chiaki_input::raton::Perfil,
    /// Acción que espera la segunda pulsación.
    pub confirmar: Option<Accion>,
    /// Extra: los comandos de las extensiones (ver `extensiones.rs`).
    pub extensiones: Vec<ComandoExt>,
}

fn si_no(v: bool) -> String {
    if v {
        t!("capture.menu.si")
    } else {
        t!("capture.menu.no")
    }
    .to_owned()
}

fn interruptor(v: bool) -> EstadoFila {
    if v {
        EstadoFila::Encendida
    } else {
        EstadoFila::Apagada
    }
}

fn sin_consola() -> (String, EstadoFila) {
    (
        t!("stream.menu.no_console").to_owned(),
        EstadoFila::NoDisponible,
    )
}

fn en_espera() -> (String, EstadoFila) {
    (t!("stream.menu.waiting").to_owned(), EstadoFila::Encendida)
}

fn necesita_gpu() -> (String, EstadoFila) {
    (t!("stream.menu.needs_gpu").to_owned(), EstadoFila::Aviso)
}

fn no_disponible_ahora() -> (String, EstadoFila) {
    (t!("stream.menu.unavailable").to_owned(), EstadoFila::Aviso)
}

/// Valor de la fila de la fluidez AMD.
pub fn valor_fluidez(d: &Datos) -> (String, EstadoFila) {
    if d.fabricante != Fabricante::Amd {
        return (
            t!("capture.fluidez.no_disponible").to_owned(),
            EstadoFila::NoDisponible,
        );
    }
    if !d.fluidez {
        return (
            t!("capture.fluidez.apagada").to_owned(),
            EstadoFila::Apagada,
        );
    }
    if !d.salida_gpu {
        return necesita_gpu();
    }
    match d.fluidez_estado {
        EstadoFluidez::Activa if d.fluidez_fps > 0 => (
            t!(
                "capture.fluidez.ritmo",
                de = d.fluidez_fps,
                a = d.fluidez_fps * 2
            ),
            EstadoFila::Encendida,
        ),
        EstadoFluidez::Activa => (
            t!("capture.fluidez.activa").to_owned(),
            EstadoFila::Encendida,
        ),
        EstadoFluidez::Preparando => (
            t!("stream.menu.preparing").to_owned(),
            EstadoFila::Encendida,
        ),
        EstadoFluidez::SinMargen => (t!("stream.menu.no_headroom").to_owned(), EstadoFila::Aviso),
        EstadoFluidez::NoDisponible => no_disponible_ahora(),
        EstadoFluidez::Apagada => en_espera(),
    }
}

/// Valor de la fila de la superresolución AMD.
pub fn valor_amd_sr(d: &Datos) -> (String, EstadoFila) {
    if d.fabricante != Fabricante::Amd {
        return (
            t!("capture.fluidez.no_disponible").to_owned(),
            EstadoFila::NoDisponible,
        );
    }
    if !d.amd_sr {
        return (
            t!("capture.fluidez.apagada").to_owned(),
            EstadoFila::Apagada,
        );
    }
    if !d.salida_gpu {
        return necesita_gpu();
    }
    match d.amd_sr_estado {
        EstadoSr::Activa => (
            t!("capture.fluidez.activa").to_owned(),
            EstadoFila::Encendida,
        ),
        EstadoSr::Preparando => (
            t!("stream.menu.preparing").to_owned(),
            EstadoFila::Encendida,
        ),
        EstadoSr::SinAmpliar => (
            t!("capture.rtx.sin_ampliar").to_owned(),
            EstadoFila::Encendida,
        ),
        EstadoSr::NoDisponible => no_disponible_ahora(),
        EstadoSr::Apagada => en_espera(),
    }
}

/// Valor de las filas de RTX Video (`vsr`: superresolución; si no, HDR).
pub fn valor_rtx(d: &Datos, vsr: bool) -> (String, EstadoFila) {
    let pedido = if vsr { d.rtx_vsr } else { d.rtx_hdr };
    if !pedido {
        return (t!("capture.rtx.apagada").to_owned(), EstadoFila::Apagada);
    }
    if !d.salida_gpu {
        return necesita_gpu();
    }
    let activa = (t!("capture.rtx.activa").to_owned(), EstadoFila::Encendida);
    match (d.rtx_estado, vsr) {
        (EstadoRtx::NoDisponible, _) => no_disponible_ahora(),
        (EstadoRtx::Apagada, _) => en_espera(),
        (EstadoRtx::Vsr | EstadoRtx::VsrHdr | EstadoRtx::VsrIntel, true) => activa,
        (EstadoRtx::Hdr | EstadoRtx::VsrHdr, false) => activa,
        // Extra: la de Intel pedida con un video más grande de lo que el driver amplía.
        (EstadoRtx::VideoGrande, true) => (intel_video_grande(), EstadoFila::Aviso),
        // Superresolución pedida, pero la ventana no es más grande que el video.
        (EstadoRtx::Hdr | EstadoRtx::SinCambios, true) => (
            t!("capture.rtx.sin_ampliar").to_owned(),
            EstadoFila::Encendida,
        ),
        // HDR pedido, pero la pantalla de la ventana no tiene el HDR de Windows encendido.
        (
            EstadoRtx::Vsr | EstadoRtx::SinCambios | EstadoRtx::VsrIntel | EstadoRtx::VideoGrande,
            false,
        ) => {
            (t!("capture.rtx.monitor_sdr").to_owned(), EstadoFila::Aviso)
        }
    }
}

/// Extra: «Solo hasta 960×540» (el tamaño de video más grande que amplía la de Intel aquí).
fn intel_video_grande() -> String {
    match chiaki_nvidia::resumen::resumen().intel_hasta {
        Some((w, h)) => t!("capture.rtx.intel_hasta", tam = format!("{w}×{h}")),
        None => t!("stream.menu.unavailable").to_owned(),
    }
}

/// Las filas del menú, agrupadas y en orden.
pub fn filas(d: &Datos) -> Vec<Fila> {
    let fila =
        |accion, grupo, icono, texto: &'static str, (valor, estado): (String, EstadoFila), tecla, peligro| Fila {
            accion,
            grupo,
            icono,
            texto: Cow::Borrowed(texto),
            valor,
            estado,
            tecla,
            peligro,
            extension: None,
        };
    let consola = || {
        if d.sesion {
            (String::new(), EstadoFila::Comando)
        } else {
            sin_consola()
        }
    };
    // Con una Xbox, el pulso de PS es el botón Xbox y el del panel táctil, el botón Vista
    // (`backend::xbox::mando_de`).
    let (boton_ps, panel) = if d.xbox {
        (t!("stream.menu.xbox_button"), t!("stream.menu.view_button"))
    } else {
        (t!("stream.menu.ps_button"), t!("stream.menu.touchpad"))
    };
    let mut v = vec![
        fila(
            Accion::BotonPs,
            Grupo::Consola,
            paths::CONSOLE,
            boton_ps,
            consola(),
            "",
            false,
        ),
        fila(
            Accion::PanelTactil,
            Grupo::Consola,
            paths::POINTER,
            panel,
            consola(),
            "",
            false,
        ),
        fila(
            Accion::Microfono,
            Grupo::Sonido,
            if d.mic && d.sesion {
                paths::MIC
            } else {
                paths::MIC_OFF
            },
            t!("stream.menu.microphone"),
            // Con una Xbox, el micrófono va por WebRTC (`chiaki_xbox::stream::Microfono`).
            if !d.sesion {
                sin_consola()
            } else if d.mic {
                (t!("stream.menu.mic_on").to_owned(), EstadoFila::Encendida)
            } else {
                (
                    t!("capture.menu.silenciado").to_owned(),
                    EstadoFila::Apagada,
                )
            },
            "",
            false,
        ),
        fila(
            Accion::Escala,
            Grupo::Imagen,
            paths::RATIO,
            t!("stream.menu.scaling"),
            (d.zoom.label().to_owned(), EstadoFila::Opcion),
            "← →",
            false,
        ),
        fila(
            Accion::PantallaCompleta,
            Grupo::Imagen,
            paths::MAXIMIZE,
            t!("capture.menu.completa"),
            (si_no(d.completa), interruptor(d.completa)),
            "F11",
            false,
        ),
        fila(
            Accion::Estadisticas,
            Grupo::Imagen,
            paths::CHART,
            t!("stream.menu.stats"),
            (si_no(d.estadisticas), interruptor(d.estadisticas)),
            "",
            false,
        ),
        fila(
            Accion::RefrescarImagen,
            Grupo::Imagen,
            paths::REFRESH,
            t!("stream.menu.refresh"),
            consola(),
            "",
            false,
        ),
    ];
    // Como en el menú de la capturadora: con una NVIDIA, RTX Video; con las demás, lo de AMD
    // (en una GPU que no es AMD sale gris, con el motivo).
    if d.fabricante == Fabricante::Nvidia {
        v.push(fila(
            Accion::RtxVsr,
            Grupo::Imagen,
            paths::SPARKLES,
            t!("capture.menu.rtx_vsr"),
            valor_rtx(d, true),
            "F7",
            false,
        ));
        v.push(fila(
            Accion::RtxHdr,
            Grupo::Imagen,
            paths::SUN,
            t!("capture.menu.rtx_hdr"),
            valor_rtx(d, false),
            "F8",
            false,
        ));
    } else if d.fabricante == Fabricante::Intel {
        // Extra: con una Intel, su superresolución (F7, como RTX Video).
        v.push(fila(
            Accion::RtxVsr,
            Grupo::Imagen,
            paths::SPARKLES,
            t!("stream.menu.intel_vsr"),
            valor_rtx(d, true),
            "F7",
            false,
        ));
    } else {
        v.push(fila(
            Accion::Fluidez,
            Grupo::Imagen,
            paths::LAYERS,
            t!("capture.menu.fluidez"),
            valor_fluidez(d),
            "F6",
            false,
        ));
        v.push(fila(
            Accion::SuperresAmd,
            Grupo::Imagen,
            paths::SPARKLES,
            t!("stream.menu.amd_sr"),
            valor_amd_sr(d),
            "",
            false,
        ));
    }
    let grabar = match d.grabando {
        Some(true) => (
            t!("capture.menu.grabando").to_owned(),
            EstadoFila::Encendida,
        ),
        Some(false) => (t!("capture.menu.no").to_owned(), EstadoFila::Apagada),
        None => ("…".to_owned(), EstadoFila::Apagada),
    };
    let directo = match (d.confirmar == Some(Accion::Directo), &d.directo) {
        (true, Some(_)) => (
            t!("capture.menu.directo_parar").to_owned(),
            EstadoFila::Confirmar,
        ),
        (true, None) => (
            t!("capture.menu.directo_empezar").to_owned(),
            EstadoFila::Confirmar,
        ),
        (false, Some(texto)) => (texto.clone(), EstadoFila::Encendida),
        (false, None) => (t!("capture.menu.no").to_owned(), EstadoFila::Apagada),
    };
    // Con una Xbox, «Reposo» corta el stream y la apaga por internet (`backend::xbox::Reposo`).
    let reposo = if !d.sesion {
        sin_consola()
    } else if d.confirmar == Some(Accion::Reposo) {
        (
            t!("stream.menu.press_again").to_owned(),
            EstadoFila::Confirmar,
        )
    } else {
        (String::new(), EstadoFila::Comando)
    };
    v.extend([
        fila(
            Accion::Clip,
            Grupo::Clips,
            paths::SCISSORS,
            t!("stream.menu.save_clip"),
            (String::new(), EstadoFila::Comando),
            "F9",
            false,
        ),
        fila(
            Accion::Grabar,
            Grupo::Clips,
            paths::RECORD,
            t!("capture.menu.grabar"),
            grabar,
            "",
            false,
        ),
        fila(
            Accion::Informe,
            Grupo::Clips,
            paths::CHART,
            t!("informe.titulo"),
            match &d.informe {
                Some(progreso) => (progreso.clone(), EstadoFila::Encendida),
                None => (
                    t!("informe.menu_min", n = d.informe_min),
                    EstadoFila::Opcion,
                ),
            },
            "",
            false,
        ),
        fila(
            Accion::Directo,
            Grupo::Clips,
            paths::RADIO,
            t!("capture.menu.directo"),
            directo,
            "",
            false,
        ),
        fila(
            Accion::Streamer,
            Grupo::Clips,
            paths::EYE_OFF,
            t!("capture.menu.streamer"),
            (si_no(d.streamer), interruptor(d.streamer)),
            "",
            false,
        ),
    ]);
    // Extra: los comandos de las extensiones, antes de lo que corta la sesión.
    v.extend(d.extensiones.iter().map(|c| Fila {
        accion: Accion::Extension(c.clave),
        grupo: Grupo::Extension(c.grupo),
        icono: c.icono,
        texto: Cow::Owned(c.texto.clone()),
        valor: c.valor.clone(),
        estado: if c.disponible { EstadoFila::Comando } else { EstadoFila::NoDisponible },
        tecla: "",
        peligro: false,
        extension: Some(c.nombre_ext.clone()),
    }));
    v.extend([
        fila(
            Accion::Reposo,
            Grupo::Sesion,
            paths::MOON,
            t!("stream.menu.rest"),
            reposo,
            "",
            true,
        ),
        fila(
            Accion::Desconectar,
            Grupo::Sesion,
            paths::LOG_OUT,
            t!("stream.menu.disconnect"),
            (String::new(), EstadoFila::Comando),
            "",
            true,
        ),
    ]);
    // Extra: el mouse como stick (solo en Windows por ahora), después del panel táctil.
    if super::raton::DISPONIBLE {
        let i = v
            .iter()
            .position(|f| f.accion == Accion::PanelTactil)
            .map_or(v.len(), |i| i + 1);
        v.insert(
            i,
            fila(
                Accion::Raton,
                Grupo::Consola,
                paths::GAMEPAD,
                t!("raton.perfil"),
                (
                    super::raton::nombre(d.raton).to_owned(),
                    EstadoFila::Opcion,
                ),
                "",
                false,
            ),
        );
    }
    v
}

/// ¿La fila `i` es la primera de su grupo? (lleva el título del grupo encima).
pub fn primera_del_grupo(filas: &[Fila], i: usize) -> bool {
    match i {
        0 => !filas.is_empty(),
        _ => filas
            .get(i)
            .zip(filas.get(i - 1))
            .is_some_and(|(f, antes)| f.grupo != antes.grupo),
    }
}

/// ¿Se cierra el menú después de usar la acción? Casi nunca: queda abierto para ver el valor
/// nuevo o el aviso, y se cierra con H, Esc, ○ o su botón ✕. Solo se cierra con los botones de
/// la consola (lo que abren se maneja en la consola, y con el menú abierto la consola no recibe
/// esas teclas), al desconectar y en el reposo ya confirmado.
pub fn cierra_al_elegir(a: Accion, confirmado: bool) -> bool {
    match a {
        Accion::BotonPs | Accion::PanelTactil | Accion::Desconectar => true,
        Accion::Reposo | Accion::Informe => confirmado,
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// Navegación (lógica pura)
// ---------------------------------------------------------------------------

/// Teclas del menú (del teclado o traducidas del control).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tecla {
    Arriba,
    Abajo,
    Izquierda,
    Derecha,
    Aceptar,
    Cerrar,
    Primera,
    Ultima,
}

/// Cómo se usa la fila elegida.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paso {
    Usar,
    Menos,
    Mas,
}

/// Lo que pasó con una tecla.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Respuesta {
    Nada,
    /// Cambió la fila elegida.
    Movida,
    Cerrar,
    Elegir(Accion, Paso),
}

/// Tecla del teclado con el menú abierto (`None` = no es del menú).
pub fn tecla_de_teclado(key: &str, shift: bool) -> Option<Tecla> {
    Some(match key {
        "up" => Tecla::Arriba,
        "down" => Tecla::Abajo,
        "tab" if shift => Tecla::Arriba,
        "tab" => Tecla::Abajo,
        "left" => Tecla::Izquierda,
        "right" => Tecla::Derecha,
        "enter" | "space" => Tecla::Aceptar,
        "escape" => Tecla::Cerrar,
        "home" => Tecla::Primera,
        "end" => Tecla::Ultima,
        _ => return None,
    })
}

/// ¿La autorrepetición de una tecla sostenida vale para esta tecla del menú? Solo para moverse
/// (↑↓, Tab); Enter, Espacio, ←→, Inicio, Fin y Esc cuentan una vez por pulsación.
pub fn se_repite(t: Tecla) -> bool {
    matches!(t, Tecla::Arriba | Tecla::Abajo)
}

/// Botones del control recién presionados → teclas del menú, en orden. ○ cierra y anula lo
/// demás; ✕ va al final (primero se mueve, luego se usa).
pub fn teclas_de_mando(nuevos: u32) -> Vec<Tecla> {
    if nuevos & BUTTON_MOON != 0 {
        return vec![Tecla::Cerrar];
    }
    [
        (BUTTON_DPAD_UP, Tecla::Arriba),
        (BUTTON_DPAD_DOWN, Tecla::Abajo),
        (BUTTON_DPAD_LEFT, Tecla::Izquierda),
        (BUTTON_DPAD_RIGHT, Tecla::Derecha),
        (BUTTON_CROSS, Tecla::Aceptar),
    ]
    .into_iter()
    .filter(|(b, _)| nuevos & b != 0)
    .map(|(_, t)| t)
    .collect()
}

/// Estado del menú que vive en [`StreamUiState`].
#[derive(Debug, Default)]
pub struct MenuStream {
    /// Fila elegida (también con el menú cerrado: al abrirlo sigue ahí).
    pub sel: usize,
    /// Desplazamiento de la lista (para que la fila elegida se vea).
    pub scroll: ScrollHandle,
    /// Última pantalla completa vista (la pone [`MenuStream::tick`]).
    pub completa: bool,
    confirmar: Option<(Accion, Instant)>,
    pulso: Option<(u32, Instant)>,
    completa_pedida: bool,
    /// Extra: minutos elegidos para el informe de rendimiento (0 = los de entrada, 5).
    informe_min: u32,
}

impl MenuStream {
    /// Extra: minutos del próximo informe de rendimiento (5 de entrada).
    pub fn minutos_informe(&self) -> u32 {
        if chiaki_media::medicion::DURACIONES_MIN.contains(&self.informe_min) {
            self.informe_min
        } else {
            5
        }
    }

    /// Extra: el siguiente (o el anterior) de 3, 5 y 10 minutos, dando la vuelta.
    pub fn cambiar_minutos_informe(&mut self, mas: bool) {
        let v = chiaki_media::medicion::DURACIONES_MIN;
        let i = v
            .iter()
            .position(|&n| n == self.minutos_informe())
            .unwrap_or(0);
        let j = if mas {
            (i + 1) % v.len()
        } else {
            (i + v.len() - 1) % v.len()
        };
        self.informe_min = v[j];
    }

    /// Aplica una tecla a la selección. Las filas no disponibles se pueden elegir (se lee el
    /// motivo) pero no usar.
    pub fn tecla(&mut self, t: Tecla, filas: &[Fila]) -> Respuesta {
        let n = filas.len();
        if n == 0 {
            return if t == Tecla::Cerrar {
                Respuesta::Cerrar
            } else {
                Respuesta::Nada
            };
        }
        self.sel = self.sel.min(n - 1);
        match t {
            Tecla::Arriba => self.sel = (self.sel + n - 1) % n,
            Tecla::Abajo => self.sel = (self.sel + 1) % n,
            Tecla::Primera => self.sel = 0,
            Tecla::Ultima => self.sel = n - 1,
            Tecla::Cerrar => return Respuesta::Cerrar,
            Tecla::Aceptar | Tecla::Izquierda | Tecla::Derecha => {
                let f = &filas[self.sel];
                return match (t, f.estado) {
                    (_, EstadoFila::NoDisponible) => Respuesta::Nada,
                    (Tecla::Aceptar, _) => Respuesta::Elegir(f.accion, Paso::Usar),
                    (Tecla::Izquierda, EstadoFila::Opcion) => {
                        Respuesta::Elegir(f.accion, Paso::Menos)
                    }
                    (Tecla::Derecha, EstadoFila::Opcion) => Respuesta::Elegir(f.accion, Paso::Mas),
                    _ => Respuesta::Nada,
                };
            }
        }
        Respuesta::Movida
    }

    /// Lo que pide confirmación: `true` si es la segunda pulsación a tiempo; si no, queda
    /// esperando la segunda. Una segunda pulsación demasiado rápida ([`CONFIRMAR_MIN`]) no
    /// cuenta y deja la espera como estaba.
    pub fn confirmar_en(&mut self, a: Accion, ahora: Instant) -> bool {
        match self.confirmar {
            Some((b, desde)) if b == a && ahora.duration_since(desde) < CONFIRMAR_MIN => false,
            Some((b, desde)) if b == a && ahora.duration_since(desde) < CONFIRMAR => {
                self.confirmar = None;
                true
            }
            _ => {
                self.confirmar = Some((a, ahora));
                false
            }
        }
    }

    /// Acción que espera la segunda pulsación (si no pasó el tiempo).
    pub fn pendiente_en(&self, ahora: Instant) -> Option<Accion> {
        self.confirmar
            .filter(|(_, desde)| ahora.duration_since(*desde) < CONFIRMAR)
            .map(|(a, _)| a)
    }

    /// Presiona `botones` del control un momento ([`chiaki_input::atajos::PULSO`]).
    pub fn pulsar_en(&mut self, botones: u32, ahora: Instant) {
        self.pulso = Some((botones, ahora));
    }

    /// Extra: el pulso pedido (botones y desde cuándo), para el hilo que manda el mando
    /// (`chiaki_input::envio`), que lo suelta solo a los [`chiaki_input::atajos::PULSO`].
    pub fn pulso(&self) -> Option<(u32, Instant)> {
        self.pulso
    }

    /// Botones del pulso en curso (0 si no hay o ya pasó).
    pub fn pulso_en(&mut self, ahora: Instant) -> u32 {
        match self.pulso {
            Some((b, desde)) if ahora.duration_since(desde) < chiaki_input::atajos::PULSO => b,
            Some(_) => {
                self.pulso = None;
                0
            }
            None => 0,
        }
    }

    /// Al cerrar el menú se olvida lo que esperaba confirmación.
    pub fn al_cerrar(&mut self) {
        self.confirmar = None;
    }

    /// 1×/frame (desde `StreamUiState::tick`): la pantalla completa pedida desde el menú (aquí
    /// hay `Window`) y la que hay ahora, para el valor de su fila.
    pub fn tick(&mut self, window: &mut Window) {
        if std::mem::take(&mut self.completa_pedida) {
            window.toggle_fullscreen();
        }
        self.completa = window.is_fullscreen();
    }
}

// ---------------------------------------------------------------------------
// Pegamento con StreamUiState
// ---------------------------------------------------------------------------

fn fabricante() -> Fabricante {
    let r = chiaki_nvidia::resumen::resumen();
    if r.es_nvidia() {
        Fabricante::Nvidia
    } else if r.es_amd() {
        Fabricante::Amd
    } else if r.es_intel() {
        Fabricante::Intel
    } else {
        Fabricante::Otro
    }
}

/// Lee del estado del stream, de los ajustes y del sink lo que muestran las filas.
pub(super) fn datos(s: &StreamUiState) -> Datos {
    let sesion = !s.fake
        && s.backend
            .sessions()
            .active()
            .is_some_and(|a| a.is_running());
    let fab = fabricante();
    let (estadisticas, fluidez, amd_sr, rtx_vsr, rtx_hdr, streamer) = {
        let st = s
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        (
            st.show_stream_stats(),
            st.amd_frc_enabled(),
            st.amd_vsr_enabled(),
            // Extra: con una Intel, la fila F7 es la de Intel.
            if fab == Fabricante::Intel {
                st.intel_vsr_enabled()
            } else {
                st.nv_rtx_vsr_enabled()
            },
            st.nv_rtx_hdr_enabled(),
            st.streamer_mode(),
        )
    };
    let gpu = s.gpu.as_ref().filter(|g| !g.is_lost());
    let (fluidez_estado, fluidez_fps) = gpu.map(|g| g.fluidez()).unwrap_or_default();
    Datos {
        sesion,
        xbox: matches!(s.host_id, crate::backend::HostId::Xbox { .. }),
        mic: s.mic_unmuted,
        zoom: s.zoom,
        completa: s.menu.completa,
        estadisticas,
        fabricante: fab,
        salida_gpu: gpu.is_some(),
        fluidez,
        fluidez_estado,
        fluidez_fps,
        amd_sr,
        amd_sr_estado: gpu.map(|g| g.amd_sr_estado()).unwrap_or_default(),
        rtx_vsr,
        rtx_hdr,
        rtx_estado: gpu.map(|g| g.rtx_estado()).unwrap_or_default(),
        grabando: crate::plus::grabando(),
        directo: crate::plus::directo(),
        streamer,
        informe: chiaki_media::medicion::progreso().map(|(va, total)| {
            t!(
                "informe.menu_progreso",
                va = chiaki_media::medicion::reloj(va),
                total = chiaki_media::medicion::reloj(total)
            )
        }),
        informe_min: s.menu.minutos_informe(),
        raton: super::raton::ajustes_de(
            &s.backend
                .settings()
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        )
        .perfil,
        confirmar: s.menu.pendiente_en(Instant::now()),
        extensiones: super::extensiones::comandos(),
    }
}

/// Tecla sostenida (autorrepetición) con el menú abierto que hay que descartar (ver
/// [`se_repite`]); la vista corta ahí el evento para que tampoco llegue a la consola.
pub(super) fn tragar_repeticion(s: &StreamUiState, key: &str, shift: bool) -> bool {
    s.panel_open
        && s.stage == Stage::Streaming
        && tecla_de_teclado(key, shift).is_some_and(|t| !se_repite(t))
}

/// Una tecla del menú (teclado o control) sobre el estado del stream.
pub(super) fn tecla(s: &mut StreamUiState, t: Tecla) {
    let filas = filas(&datos(s));
    match s.menu.tecla(t, &filas) {
        Respuesta::Nada => {}
        Respuesta::Movida => s.menu.scroll.scroll_to_item(s.menu.sel),
        Respuesta::Cerrar => cerrar(s),
        Respuesta::Elegir(a, p) => elegir(s, a, p),
    }
}

/// Clic del ratón en una fila.
pub(super) fn clic(s: &mut StreamUiState, a: Accion) {
    let filas = filas(&datos(s));
    let Some(i) = filas.iter().position(|f| f.accion == a) else {
        return;
    };
    s.menu.sel = i;
    if filas[i].estado != EstadoFila::NoDisponible {
        elegir(s, a, Paso::Usar);
    }
}

fn cerrar(s: &mut StreamUiState) {
    s.panel_open = false;
    s.menu.al_cerrar();
}

fn elegir(s: &mut StreamUiState, a: Accion, p: Paso) {
    if ejecutar(s, a, p) {
        cerrar(s);
    }
}

/// Hace la acción; devuelve si hay que cerrar el menú.
fn ejecutar(s: &mut StreamUiState, a: Accion, p: Paso) -> bool {
    let ahora = Instant::now();
    let sesion = s.backend.sessions().active();
    let mut confirmado = false;
    match a {
        Accion::BotonPs | Accion::PanelTactil => {
            if sesion.is_some() {
                let boton = if a == Accion::BotonPs {
                    BUTTON_PS
                } else {
                    BUTTON_TOUCHPAD
                };
                s.menu.pulsar_en(boton, ahora);
            }
        }
        Accion::Microfono => s.toggle_mic(),
        Accion::Escala => {
            // Tres modos en círculo: «anterior» = dos veces «siguiente».
            s.cycle_zoom();
            if p == Paso::Menos {
                s.cycle_zoom();
            }
        }
        Accion::PantallaCompleta => s.menu.completa_pedida = true,
        Accion::Estadisticas => alternar_estadisticas(s),
        Accion::RefrescarImagen => {
            if let Some(sesion) = &sesion {
                sesion.request_idr();
            }
        }
        Accion::Fluidez => s.alternar_fluidez(),
        Accion::SuperresAmd => alternar_amd_sr(s),
        Accion::RtxVsr => alternar_rtx(s, true),
        Accion::RtxHdr => alternar_rtx(s, false),
        Accion::Clip => crate::plus::guardar_clip(),
        Accion::Grabar => crate::plus::alternar_grabacion(),
        // Extra: el mouse como stick: el perfil siguiente (o el anterior con ←); vale al cerrar
        // el menú.
        Accion::Raton => {
            let mut st = s
                .backend
                .settings()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let perfil = chiaki_input::raton::Perfil::de_clave(&st.plus_raton_perfil())
                .otro(p != Paso::Menos);
            st.set_plus_raton_perfil(perfil.clave().to_owned());
            if let Err(e) = st.save() {
                tracing::warn!("stream: could not save the mouse profile: {e}");
            }
        }
        // Extra: el menú se cierra al empezar a medir (para jugar); ← → cambian los minutos.
        Accion::Informe => match (chiaki_media::medicion::activa(), p) {
            (true, Paso::Usar) => crate::plus::parar_informe(),
            (true, _) => {}
            (false, Paso::Usar) => {
                confirmado = crate::plus::empezar_informe(s.menu.minutos_informe());
            }
            (false, paso) => s.menu.cambiar_minutos_informe(paso == Paso::Mas),
        },
        Accion::Directo => {
            if s.menu.confirmar_en(Accion::Directo, ahora) {
                crate::plus::alternar_directo();
            }
        }
        Accion::Streamer => {
            let mut st = s
                .backend
                .settings()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            crate::plus::alternar_streamer(&mut st);
        }
        Accion::Reposo => {
            confirmado = s.menu.confirmar_en(Accion::Reposo, ahora);
            if confirmado {
                // Como el «Modo reposo» del diálogo de desconectar: el Quit que llega después
                // no debe mandar un segundo reposo (disconnect_action «sleep»).
                s.goto_bed();
                s.mark_auto_bed_sent();
            }
        }
        Accion::Desconectar => s.pedir_desconexion = true,
        // Extra: le llega a la extensión en su hilo; el menú queda abierto para ver el valor
        // nuevo de la fila.
        Accion::Extension(clave) => super::extensiones::usar(clave),
    }
    cierra_al_elegir(a, confirmado)
}

fn alternar_estadisticas(s: &mut StreamUiState) {
    let mut st = s
        .backend
        .settings()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let v = !st.show_stream_stats();
    st.set_show_stream_stats(v);
    if let Err(e) = st.save() {
        tracing::warn!("stream: could not save the stats setting: {e}");
    }
}

/// Superresolución AMD encendida o apagada (vale desde el siguiente fotograma y queda
/// guardada para los siguientes streams).
fn alternar_amd_sr(s: &mut StreamUiState) {
    let v = {
        let mut st = s
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let v = !st.amd_vsr_enabled();
        st.set_amd_vsr_enabled(v);
        if let Err(e) = st.save() {
            tracing::warn!("stream: could not save AMD super resolution: {e}");
        }
        v
    };
    if let Some(gpu) = &s.gpu {
        gpu.set_amd_sr(v);
    }
}

/// F7/F8 y el menú: RTX Video (`vsr`: superresolución; si no, HDR) encendido o apagado. Vale
/// desde el siguiente fotograma y queda guardado, como la fluidez AMD con F6.
pub(super) fn alternar_rtx(s: &mut StreamUiState, vsr: bool) {
    // Extra: con una Intel, F7 es su superresolución (no hay HDR: F8 no hace nada).
    if chiaki_nvidia::resumen::resumen().es_intel() {
        if vsr {
            alternar_intel(s);
        }
        return;
    }
    let (activa, pide_vsr, pide_hdr) = {
        let mut st = s
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let activa = if vsr {
            let v = !st.nv_rtx_vsr_enabled();
            st.set_nv_rtx_vsr_enabled(v);
            v
        } else {
            let v = !st.nv_rtx_hdr_enabled();
            st.set_nv_rtx_hdr_enabled(v);
            v
        };
        if let Err(e) = st.save() {
            tracing::warn!("stream: could not save RTX Video: {e}");
        }
        (activa, st.nv_rtx_vsr_enabled(), st.nv_rtx_hdr_enabled())
    };
    // Lo mismo que al empezar la sesión: solo lo que tiene esta PC.
    let (hay_vsr, hay_hdr) = chiaki_render::gpu_sink::rtx::disponible();
    if let Some(gpu) = &s.gpu {
        gpu.set_rtx(pide_vsr && hay_vsr, pide_hdr && hay_hdr);
    }
    let es_nvidia = chiaki_nvidia::resumen::resumen().es_nvidia();
    crate::plus::avisar(match (activa, vsr) {
        (true, _) if !es_nvidia => t!("capture.rtx.no_nvidia_aviso"),
        (true, true) => t!("stream.menu.rtx_vsr_on"),
        (false, true) => t!("capture.rtx.vsr_apagada_aviso"),
        (true, false) => t!("capture.rtx.hdr_encendido"),
        (false, false) => t!("capture.rtx.hdr_apagado_aviso"),
    });
}

/// Extra: F7 y el menú con una Intel: su superresolución encendida o apagada. Vale desde el
/// siguiente fotograma y queda guardada.
fn alternar_intel(s: &mut StreamUiState) {
    let activa = {
        let mut st = s
            .backend
            .settings()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let v = !st.intel_vsr_enabled();
        st.set_intel_vsr_enabled(v);
        if let Err(e) = st.save() {
            tracing::warn!("stream: could not save Intel super resolution: {e}");
        }
        v
    };
    let r = chiaki_nvidia::resumen::resumen();
    if let Some(gpu) = &s.gpu {
        gpu.set_rtx(chiaki_render::gpu_sink::rtx::pedir_vsr(false, activa), false);
    }
    let aviso = match (activa, r.intel_hasta) {
        (true, Some((w, h))) if r.intel_vsr() => {
            t!("stream.menu.intel_vsr_on", tam = format!("{w}×{h}"))
        }
        (true, _) => t!("stream.menu.intel_no_disponible").to_owned(),
        (false, _) => t!("stream.menu.intel_vsr_off").to_owned(),
    };
    crate::plus::avisar(&aviso);
}

// ---------------------------------------------------------------------------
// Vista
// ---------------------------------------------------------------------------

/// Distancia del menú al borde de arriba: debajo del botón ⚙ (40 px) y su margen.
const ARRIBA: f32 = 64.0;
const ANCHO: f32 = 400.0;
const ALTO_FILA: f32 = 36.0;

/// Lo que pinta [`view`], sacado del estado en una sola lectura.
pub(super) struct Vista {
    filas: Vec<Fila>,
    sel: usize,
    scroll: ScrollHandle,
    alto_max: f32,
}

/// Arma la vista del menú para una ventana de `alto_ventana` px.
pub(super) fn vista(s: &StreamUiState, alto_ventana: f32) -> Vista {
    let filas = filas(&datos(s));
    Vista {
        sel: s.menu.sel.min(filas.len().saturating_sub(1)),
        filas,
        scroll: s.menu.scroll.clone(),
        alto_max: (alto_ventana - ARRIBA - theme::SP_4).max(160.0),
    }
}

fn color_valor(estado: EstadoFila) -> gpui::Hsla {
    match estado {
        EstadoFila::Encendida => theme::success(),
        EstadoFila::Aviso | EstadoFila::Confirmar => theme::warn(),
        EstadoFila::Opcion => theme::text_primary(),
        EstadoFila::Comando | EstadoFila::Apagada => theme::text_secondary(),
        EstadoFila::NoDisponible => theme::text_disabled(),
    }
}

fn titulo_grupo(f: &Fila, i: usize) -> AnyElement {
    div()
        .pt(px(theme::SP_2))
        .pb(px(theme::SP_1))
        .px(px(theme::SP_2))
        .text_size(px(theme::SIZE_CAPTION))
        .font_weight(gpui::FontWeight(theme::WEIGHT_CAPTION))
        .text_color(theme::text_secondary())
        .overflow_hidden()
        .whitespace_nowrap()
        .debug_selector(move || format!("stream-menu-grupo-{i}"))
        .child(titulo_de(f).to_uppercase())
        .into_any_element()
}

fn fila_vista(f: &Fila, i: usize, elegida: bool, titulo: bool) -> AnyElement {
    let disponible = f.estado != EstadoFila::NoDisponible;
    let color_texto = if !disponible {
        theme::text_disabled()
    } else if f.peligro {
        theme::danger()
    } else {
        theme::text_primary()
    };
    let color_icono = match (disponible, f.peligro, f.estado) {
        (false, _, _) => theme::text_disabled(),
        (true, true, _) => theme::danger(),
        (true, false, EstadoFila::Encendida) => theme::accent(),
        _ => theme::text_secondary(),
    };
    let valor = if f.estado == EstadoFila::Opcion {
        format!("‹ {} ›", f.valor)
    } else {
        f.valor.clone()
    };
    let accion = f.accion;
    let mut fila = div()
        .id(("stream-menu-fila", i))
        .flex()
        .items_center()
        .gap(px(theme::SP_3))
        .h(px(ALTO_FILA))
        .px(px(theme::SP_2))
        .rounded(px(theme::RADIUS_MD))
        // Borde siempre de 2 px (transparente sin foco) para que nada salte al moverse.
        .border_2()
        .border_color(if elegida {
            theme::accent()
        } else {
            gpui::transparent_black()
        })
        .when(elegida, |d| d.bg(theme::surface2()))
        .debug_selector(move || format!("stream-menu-fila-{i}"))
        .child(icons::icon(f.icono, 18.0, color_icono))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_size(px(theme::SIZE_BODY))
                .font_weight(gpui::FontWeight(if elegida {
                    theme::WEIGHT_HEADLINE
                } else {
                    theme::WEIGHT_BODY
                }))
                .text_color(color_texto)
                .child(f.texto.to_string()),
        )
        .when(!valor.is_empty(), |d| {
            d.child(
                div()
                    .flex_shrink_0()
                    .max_w(px(170.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(px(theme::SIZE_CAPTION))
                    .font_weight(gpui::FontWeight(theme::WEIGHT_CAPTION))
                    .text_color(color_valor(f.estado))
                    .child(valor),
            )
        })
        .when(!f.tecla.is_empty(), |d| {
            d.child(
                div()
                    .flex_shrink_0()
                    .px(px(theme::SP_1))
                    .rounded(px(theme::RADIUS_SM))
                    .border_1()
                    .border_color(theme::outline())
                    .text_size(px(10.0))
                    .text_color(theme::text_secondary())
                    .child(f.tecla),
            )
        });
    if disponible {
        fila = fila
            .cursor_pointer()
            .hover(|s| s.bg(theme::surface2()))
            .on_click(
                move |_ev: &ClickEvent, _window: &mut Window, cx: &mut App| {
                    if cx.has_global::<StreamUiState>() {
                        clic(cx.global_mut::<StreamUiState>(), accion);
                    }
                },
            );
    }
    // El título del grupo va dentro del hijo de su primera fila: así la lista tiene un hijo
    // por fila y, al bajar con el teclado, el título se ve junto con ella.
    div()
        .flex()
        .flex_col()
        .when(titulo, |d| d.child(titulo_grupo(f, i)))
        .child(fila)
        .into_any_element()
}

/// Estadísticas compactas de la cabecera (siempre, aunque la fila del HUD esté apagada).
fn resumen(snap: &StreamSnapshot) -> AnyElement {
    let s = &snap.stats;
    let guion = || "—".to_owned();
    let chips = [
        super::hud::stat_badge(
            t!("stream.hud.bitrate"),
            if s.bitrate_mbit > 0.0 {
                format!("{} Mbit/s", super::hud::f1(s.bitrate_mbit))
            } else {
                guion()
            },
        ),
        super::hud::stat_badge(
            t!("stream.hud.rtt"),
            s.rtt_ms
                .map(|v| format!("{} ms", super::hud::f1(v)))
                .unwrap_or_else(guion),
        ),
        super::hud::stat_badge(
            t!("stream.hud.loss"),
            s.loss_pct
                .map(|v| format!("{} %", super::hud::f1(v)))
                .unwrap_or_else(guion),
        ),
        super::hud::stat_badge(
            t!("stream.hud.fps"),
            if s.fps > 0.5 {
                super::hud::f1(s.fps)
            } else {
                guion()
            },
        ),
    ];
    div()
        .flex()
        .flex_wrap()
        .gap(px(theme::SP_1))
        .children(chips)
        .into_any_element()
}

fn boton_cerrar() -> AnyElement {
    div()
        .id("stream-menu-cerrar")
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .size(px(28.0))
        .rounded(px(theme::RADIUS_SM))
        .cursor_pointer()
        .hover(|s| s.bg(theme::surface2()))
        .child(icons::icon(paths::CLOSE, 16.0, theme::text_secondary()))
        .on_click(|_ev: &ClickEvent, _window: &mut Window, cx: &mut App| {
            if cx.has_global::<StreamUiState>() {
                cerrar(cx.global_mut::<StreamUiState>());
            }
        })
        .into_any_element()
}

/// El menú (panel de vidrio a la derecha, debajo del botón ⚙).
pub(super) fn view(v: Vista, snap: &StreamSnapshot) -> AnyElement {
    let cabecera = div()
        .flex()
        .flex_col()
        .gap(px(theme::SP_2))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(theme::SP_2))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(theme::SIZE_TITLE))
                        .font_weight(gpui::FontWeight(theme::WEIGHT_TITLE))
                        .text_color(theme::text_primary())
                        .child(t!("capture.menu.titulo")),
                )
                .child(
                    div()
                        .text_size(px(theme::SIZE_CAPTION))
                        .text_color(theme::text_secondary())
                        .child(t!("stream.menu.close")),
                )
                .child(boton_cerrar()),
        )
        .child(super::hud::live_badge(snap))
        .child(resumen(snap));

    let filas: Vec<AnyElement> = v
        .filas
        .iter()
        .enumerate()
        .map(|(i, f)| fila_vista(f, i, i == v.sel, primera_del_grupo(&v.filas, i)))
        .collect();
    let lista = div()
        .id("stream-menu-lista")
        .flex()
        .flex_col()
        .gap(px(2.0))
        // Altura acotada por el panel: sin min_h_0 la lista crece y se corta en vez de
        // desplazarse (ver `pages/settings.rs`).
        .flex_shrink()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(&v.scroll)
        .children(filas);

    let pie = div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .pt(px(theme::SP_2))
        .border_t_1()
        .border_color(theme::hairline())
        .text_size(px(theme::SIZE_CAPTION))
        .text_color(theme::text_secondary())
        .child(t!("stream.menu.hint_keys"))
        .child(t!("stream.menu.hint_pad"));

    div()
        .id("stream-menu")
        // Los clics en el panel no llegan al video de abajo (doble clic = pantalla completa).
        .occlude()
        .absolute()
        .top(px(ARRIBA))
        .right_4()
        .w(px(ANCHO))
        .max_h(px(v.alto_max))
        .flex()
        .flex_col()
        .gap(px(theme::SP_3))
        .p(px(theme::SP_4))
        .rounded(px(theme::RADIUS_LG))
        .bg(theme::glass())
        .border_1()
        .border_color(theme::outline())
        .shadow(vec![gpui::BoxShadow {
            color: gpui::black().opacity(0.32),
            offset: gpui::point(px(0.0), px(4.0)),
            blur_radius: px(24.0),
            spread_radius: px(0.0),
        }])
        .child(cabecera)
        .child(lista)
        .child(pie)
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Pruebas
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn datos() -> Datos {
        Datos {
            sesion: true,
            xbox: false,
            mic: false,
            zoom: ZoomMode::Fit,
            completa: false,
            estadisticas: false,
            fabricante: Fabricante::Amd,
            salida_gpu: true,
            fluidez: false,
            fluidez_estado: EstadoFluidez::Apagada,
            fluidez_fps: 0,
            amd_sr: false,
            amd_sr_estado: EstadoSr::Apagada,
            rtx_vsr: false,
            rtx_hdr: false,
            rtx_estado: EstadoRtx::Apagada,
            grabando: Some(false),
            directo: None,
            streamer: false,
            informe: None,
            informe_min: 5,
            raton: chiaki_input::raton::Perfil::Apagado,
            confirmar: None,
            extensiones: Vec::new(),
        }
    }

    /// Dos extensiones: «Marcas» con dos comandos (el segundo en gris) y «Otra» con uno.
    fn con_extensiones() -> Datos {
        let c = |grupo: u64, clave: u64, nombre: &str, texto: &str, disponible: bool| ComandoExt {
            clave,
            grupo,
            ext: nombre.to_lowercase(),
            comando: texto.to_lowercase(),
            nombre_ext: nombre.into(),
            texto: texto.into(),
            icono: paths::MAP_PIN,
            valor: if disponible { "3".into() } else { String::new() },
            disponible,
        };
        let mut d = datos();
        d.extensiones = vec![
            c(1, 11, "Marcas", "Marcar", true),
            c(1, 12, "Marcas", "Borrar", false),
            c(2, 21, "Otra", "Hacer", true),
        ];
        d
    }

    #[test]
    fn con_xbox_solo_lo_que_funciona() {
        let d = Datos {
            xbox: true,
            ..datos()
        };
        let f = filas(&d);
        // El micrófono y «Reposo» también (por WebRTC y apagándola por internet).
        assert_eq!(fila(&f, Accion::Microfono).estado, EstadoFila::Apagada);
        let mic = filas(&Datos { mic: true, ..d });
        assert_eq!(fila(&mic, Accion::Microfono).estado, EstadoFila::Encendida);
        // Los botones (con nombres de Xbox), pedir un cuadro completo y desconectar sí.
        assert_eq!(
            fila(&f, Accion::BotonPs).texto,
            t!("stream.menu.xbox_button")
        );
        assert_eq!(
            fila(&f, Accion::PanelTactil).texto,
            t!("stream.menu.view_button")
        );
        for a in [
            Accion::BotonPs,
            Accion::PanelTactil,
            Accion::RefrescarImagen,
            Accion::Reposo,
        ] {
            assert_eq!(fila(&f, a).estado, EstadoFila::Comando, "{a:?}");
        }
        assert_ne!(
            fila(&f, Accion::Desconectar).estado,
            EstadoFila::NoDisponible
        );
    }

    fn fila(f: &[Fila], a: Accion) -> Fila {
        f.iter()
            .find(|x| x.accion == a)
            .unwrap_or_else(|| panic!("falta {a:?}"))
            .clone()
    }

    fn acciones(f: &[Fila]) -> Vec<Accion> {
        f.iter().map(|x| x.accion).collect()
    }

    #[test]
    fn filas_segun_la_gpu() {
        let mut d = datos();
        let f = filas(&d);
        assert!(acciones(&f).contains(&Accion::Fluidez));
        assert!(acciones(&f).contains(&Accion::SuperresAmd));
        assert!(!acciones(&f).contains(&Accion::RtxVsr));
        assert_eq!(fila(&f, Accion::Fluidez).tecla, "F6");

        d.fabricante = Fabricante::Nvidia;
        let f = filas(&d);
        assert!(acciones(&f).contains(&Accion::RtxVsr));
        assert!(acciones(&f).contains(&Accion::RtxHdr));
        assert!(!acciones(&f).contains(&Accion::Fluidez));
        assert!(!acciones(&f).contains(&Accion::SuperresAmd));
        assert_eq!(fila(&f, Accion::RtxVsr).tecla, "F7");
        assert_eq!(fila(&f, Accion::RtxHdr).tecla, "F8");

        // Otra GPU: lo de AMD sale, pero gris y con el motivo.
        d.fabricante = Fabricante::Otro;
        let f = filas(&d);
        for a in [Accion::Fluidez, Accion::SuperresAmd] {
            let x = fila(&f, a);
            assert_eq!(x.estado, EstadoFila::NoDisponible, "{a:?}");
            assert_eq!(x.valor, t!("capture.fluidez.no_disponible"));
        }

        // Extra: Intel: solo su superresolución, en F7 (sin HDR ni lo de AMD).
        d.fabricante = Fabricante::Intel;
        let f = filas(&d);
        assert!(acciones(&f).contains(&Accion::RtxVsr));
        assert!(!acciones(&f).contains(&Accion::RtxHdr));
        assert!(!acciones(&f).contains(&Accion::Fluidez));
        assert!(!acciones(&f).contains(&Accion::SuperresAmd));
        let x = fila(&f, Accion::RtxVsr);
        assert_eq!(x.tecla, "F7");
        assert_eq!(x.texto, t!("stream.menu.intel_vsr"));
    }

    /// Extra: lo que dice la fila de la superresolución de Intel según el sink.
    #[test]
    fn valor_de_la_superresolucion_intel() {
        let mut d = datos();
        d.fabricante = Fabricante::Intel;
        d.salida_gpu = true;
        d.rtx_vsr = true;
        d.rtx_estado = EstadoRtx::VsrIntel;
        assert_eq!(
            valor_rtx(&d, true),
            (t!("capture.rtx.activa").to_owned(), EstadoFila::Encendida)
        );
        d.rtx_estado = EstadoRtx::VideoGrande;
        assert_eq!(valor_rtx(&d, true).1, EstadoFila::Aviso);
        d.rtx_vsr = false;
        assert_eq!(valor_rtx(&d, true).1, EstadoFila::Apagada);
    }

    #[test]
    fn sin_consola_lo_de_la_consola_sale_gris() {
        let mut d = datos();
        d.sesion = false;
        let f = filas(&d);
        for a in [
            Accion::BotonPs,
            Accion::PanelTactil,
            Accion::Microfono,
            Accion::RefrescarImagen,
            Accion::Reposo,
        ] {
            let x = fila(&f, a);
            assert_eq!(x.estado, EstadoFila::NoDisponible, "{a:?}");
            assert_eq!(x.valor, t!("stream.menu.no_console"), "{a:?}");
        }
        // Lo demás sigue disponible (también en el modo de prueba).
        for a in [
            Accion::Escala,
            Accion::PantallaCompleta,
            Accion::Estadisticas,
            Accion::Clip,
            Accion::Desconectar,
        ] {
            assert_ne!(fila(&f, a).estado, EstadoFila::NoDisponible, "{a:?}");
        }
        assert_eq!(fila(&f, Accion::Microfono).icono, paths::MIC_OFF);
    }

    #[test]
    fn interruptores_y_valores() {
        let mut d = datos();
        let f = filas(&d);
        assert_eq!(fila(&f, Accion::Microfono).estado, EstadoFila::Apagada);
        assert_eq!(
            fila(&f, Accion::Microfono).valor,
            t!("capture.menu.silenciado")
        );
        assert_eq!(fila(&f, Accion::Escala).estado, EstadoFila::Opcion);
        assert_eq!(fila(&f, Accion::Escala).valor, ZoomMode::Fit.label());
        assert_eq!(
            fila(&f, Accion::PantallaCompleta).valor,
            t!("capture.menu.no")
        );
        assert_eq!(fila(&f, Accion::Grabar).estado, EstadoFila::Apagada);

        d.mic = true;
        d.completa = true;
        d.estadisticas = true;
        d.streamer = true;
        d.zoom = ZoomMode::Stretch;
        d.grabando = Some(true);
        d.directo = Some("En directo · 1:02".into());
        let f = filas(&d);
        assert_eq!(fila(&f, Accion::Microfono).estado, EstadoFila::Encendida);
        assert_eq!(fila(&f, Accion::Microfono).icono, paths::MIC);
        assert_eq!(fila(&f, Accion::Microfono).valor, t!("stream.menu.mic_on"));
        for a in [
            Accion::PantallaCompleta,
            Accion::Estadisticas,
            Accion::Streamer,
            Accion::Grabar,
            Accion::Directo,
        ] {
            assert_eq!(fila(&f, a).estado, EstadoFila::Encendida, "{a:?}");
        }
        assert_eq!(fila(&f, Accion::Escala).valor, ZoomMode::Stretch.label());
        assert_eq!(fila(&f, Accion::Directo).valor, "En directo · 1:02");
        // OBS todavía no contestó: «…».
        d.grabando = None;
        assert_eq!(fila(&filas(&d), Accion::Grabar).valor, "…");
    }

    #[test]
    fn fila_del_raton() {
        let mut d = datos();
        let f = filas(&d);
        if !super::super::raton::DISPONIBLE {
            assert!(!acciones(&f).contains(&Accion::Raton));
            return;
        }
        let a = acciones(&f);
        let i = a.iter().position(|x| *x == Accion::Raton).unwrap();
        assert_eq!(a[i - 1], Accion::PanelTactil);
        let x = fila(&f, Accion::Raton);
        assert_eq!((x.estado, x.grupo), (EstadoFila::Opcion, Grupo::Consola));
        assert_eq!(x.valor, t!("raton.apagado"));
        d.raton = chiaki_input::raton::Perfil::Conducir;
        assert_eq!(fila(&filas(&d), Accion::Raton).valor, t!("raton.conducir"));
    }

    #[test]
    fn fila_del_informe() {
        let mut d = datos();
        let f = fila(&filas(&d), Accion::Informe);
        assert_eq!(f.estado, EstadoFila::Opcion);
        assert_eq!(f.valor, t!("informe.menu_min", n = 5));
        assert_eq!(f.grupo, Grupo::Clips);
        d.informe = Some("1:23 de 5:00".into());
        let f = fila(&filas(&d), Accion::Informe);
        assert_eq!((f.estado, f.valor.as_str()), (EstadoFila::Encendida, "1:23 de 5:00"));
        let mut m = MenuStream::default();
        assert_eq!(m.minutos_informe(), 5);
        m.cambiar_minutos_informe(true);
        assert_eq!(m.minutos_informe(), 10);
        m.cambiar_minutos_informe(true);
        assert_eq!(m.minutos_informe(), 3);
        m.cambiar_minutos_informe(false);
        assert_eq!(m.minutos_informe(), 10);
        assert!(cierra_al_elegir(Accion::Informe, true));
        assert!(!cierra_al_elegir(Accion::Informe, false));
    }

    #[test]
    fn confirmaciones_en_las_filas() {
        let mut d = datos();
        assert_eq!(fila(&filas(&d), Accion::Reposo).estado, EstadoFila::Comando);
        d.confirmar = Some(Accion::Reposo);
        let f = filas(&d);
        assert_eq!(fila(&f, Accion::Reposo).estado, EstadoFila::Confirmar);
        assert_eq!(
            fila(&f, Accion::Reposo).valor,
            t!("stream.menu.press_again")
        );
        assert_eq!(fila(&f, Accion::Directo).estado, EstadoFila::Apagada);
        d.confirmar = Some(Accion::Directo);
        assert_eq!(
            fila(&filas(&d), Accion::Directo).valor,
            t!("capture.menu.directo_empezar")
        );
        d.directo = Some("En directo".into());
        assert_eq!(
            fila(&filas(&d), Accion::Directo).valor,
            t!("capture.menu.directo_parar")
        );
        assert!(fila(&filas(&d), Accion::Reposo).peligro);
        assert!(fila(&filas(&d), Accion::Desconectar).peligro);
    }

    #[test]
    fn fluidez_y_superresolucion_amd() {
        let mut d = datos();
        assert_eq!(valor_fluidez(&d).1, EstadoFila::Apagada);
        d.fluidez = true;
        d.salida_gpu = false;
        assert_eq!(valor_fluidez(&d), necesita_gpu());
        d.salida_gpu = true;
        assert_eq!(valor_fluidez(&d), en_espera());
        d.fluidez_estado = EstadoFluidez::Preparando;
        assert_eq!(valor_fluidez(&d).0, t!("stream.menu.preparing"));
        d.fluidez_estado = EstadoFluidez::Activa;
        assert_eq!(valor_fluidez(&d).0, t!("capture.fluidez.activa"));
        d.fluidez_fps = 30;
        assert_eq!(
            valor_fluidez(&d),
            (
                t!("capture.fluidez.ritmo", de = 30, a = 60),
                EstadoFila::Encendida
            )
        );
        d.fluidez_estado = EstadoFluidez::SinMargen;
        assert_eq!(valor_fluidez(&d).1, EstadoFila::Aviso);
        d.fluidez_estado = EstadoFluidez::NoDisponible;
        assert_eq!(valor_fluidez(&d), no_disponible_ahora());

        assert_eq!(valor_amd_sr(&d).1, EstadoFila::Apagada);
        d.amd_sr = true;
        assert_eq!(valor_amd_sr(&d), en_espera());
        d.amd_sr_estado = EstadoSr::Activa;
        assert_eq!(valor_amd_sr(&d).1, EstadoFila::Encendida);
        d.amd_sr_estado = EstadoSr::SinAmpliar;
        assert_eq!(valor_amd_sr(&d).0, t!("capture.rtx.sin_ampliar"));
        d.amd_sr_estado = EstadoSr::NoDisponible;
        assert_eq!(valor_amd_sr(&d).1, EstadoFila::Aviso);
        d.fabricante = Fabricante::Nvidia;
        assert_eq!(valor_amd_sr(&d).1, EstadoFila::NoDisponible);
    }

    #[test]
    fn rtx_video() {
        let mut d = datos();
        d.fabricante = Fabricante::Nvidia;
        assert_eq!(valor_rtx(&d, true).1, EstadoFila::Apagada);
        d.rtx_vsr = true;
        d.rtx_hdr = true;
        assert_eq!(valor_rtx(&d, true), en_espera());
        d.rtx_estado = EstadoRtx::Vsr;
        assert_eq!(valor_rtx(&d, true).0, t!("capture.rtx.activa"));
        // HDR pedido pero la pantalla no tiene HDR: aviso.
        assert_eq!(
            valor_rtx(&d, false),
            (t!("capture.rtx.monitor_sdr").to_owned(), EstadoFila::Aviso)
        );
        d.rtx_estado = EstadoRtx::Hdr;
        assert_eq!(valor_rtx(&d, false).1, EstadoFila::Encendida);
        assert_eq!(valor_rtx(&d, true).0, t!("capture.rtx.sin_ampliar"));
        d.rtx_estado = EstadoRtx::VsrHdr;
        assert_eq!(valor_rtx(&d, true).1, EstadoFila::Encendida);
        assert_eq!(valor_rtx(&d, false).1, EstadoFila::Encendida);
        d.rtx_estado = EstadoRtx::NoDisponible;
        assert_eq!(valor_rtx(&d, true), no_disponible_ahora());
        d.salida_gpu = false;
        assert_eq!(valor_rtx(&d, false), necesita_gpu());
    }

    #[test]
    fn grupos_seguidos_y_con_titulo() {
        for fab in [Fabricante::Nvidia, Fabricante::Amd, Fabricante::Otro] {
            let mut d = datos();
            d.fabricante = fab;
            let f = filas(&d);
            // Cada grupo sale una sola vez y en orden (un título por grupo).
            let mut vistos: Vec<Grupo> = Vec::new();
            for (i, x) in f.iter().enumerate() {
                if primera_del_grupo(&f, i) {
                    assert!(!vistos.contains(&x.grupo), "{:?} partido", x.grupo);
                    vistos.push(x.grupo);
                }
            }
            assert_eq!(
                vistos,
                [
                    Grupo::Consola,
                    Grupo::Sonido,
                    Grupo::Imagen,
                    Grupo::Clips,
                    Grupo::Sesion
                ]
            );
            assert_eq!(f.last().map(|x| x.accion), Some(Accion::Desconectar));
        }
        assert!(!primera_del_grupo(&[], 0));
    }

    #[test]
    fn cada_fila_tiene_icono_y_texto() {
        for fab in [Fabricante::Nvidia, Fabricante::Amd] {
            let mut d = datos();
            d.fabricante = fab;
            for f in filas(&d) {
                assert!(
                    crate::icons::ICONS.iter().any(|(p, _)| *p == f.icono),
                    "{:?}: ícono {} sin registrar",
                    f.accion,
                    f.icono
                );
                assert!(!f.texto.is_empty(), "{:?}", f.accion);
            }
        }
    }

    #[test]
    fn navega_con_vuelta_y_saltos() {
        let f = filas(&datos());
        let n = f.len();
        let mut m = MenuStream::default();
        assert_eq!(m.tecla(Tecla::Arriba, &f), Respuesta::Movida);
        assert_eq!(m.sel, n - 1, "de la primera a la última");
        assert_eq!(m.tecla(Tecla::Abajo, &f), Respuesta::Movida);
        assert_eq!(m.sel, 0, "y de vuelta");
        m.tecla(Tecla::Ultima, &f);
        assert_eq!(f[m.sel].accion, Accion::Desconectar);
        m.tecla(Tecla::Primera, &f);
        assert_eq!(m.sel, 0);
        assert_eq!(m.tecla(Tecla::Cerrar, &f), Respuesta::Cerrar);
        // Una selección vieja fuera de rango no rompe nada.
        m.sel = 99;
        assert_eq!(m.tecla(Tecla::Abajo, &f), Respuesta::Movida);
        assert_eq!(m.sel, 0);
        let mut vacio = MenuStream::default();
        assert_eq!(vacio.tecla(Tecla::Aceptar, &[]), Respuesta::Nada);
        assert_eq!(vacio.tecla(Tecla::Cerrar, &[]), Respuesta::Cerrar);
    }

    #[test]
    fn aceptar_y_flechas_de_lado() {
        let f = filas(&datos());
        let mut m = MenuStream {
            sel: f.iter().position(|x| x.accion == Accion::Escala).unwrap(),
            ..MenuStream::default()
        };
        assert_eq!(
            m.tecla(Tecla::Derecha, &f),
            Respuesta::Elegir(Accion::Escala, Paso::Mas)
        );
        assert_eq!(
            m.tecla(Tecla::Izquierda, &f),
            Respuesta::Elegir(Accion::Escala, Paso::Menos)
        );
        assert_eq!(
            m.tecla(Tecla::Aceptar, &f),
            Respuesta::Elegir(Accion::Escala, Paso::Usar)
        );
        // ← → no hacen nada fuera de las opciones.
        m.sel = f
            .iter()
            .position(|x| x.accion == Accion::Microfono)
            .unwrap();
        assert_eq!(m.tecla(Tecla::Derecha, &f), Respuesta::Nada);
        assert_eq!(
            m.tecla(Tecla::Aceptar, &f),
            Respuesta::Elegir(Accion::Microfono, Paso::Usar)
        );
        // Lo no disponible se puede elegir (para leer el motivo) pero no usar.
        let mut d = datos();
        d.sesion = false;
        let f = filas(&d);
        m.sel = f.iter().position(|x| x.accion == Accion::BotonPs).unwrap();
        assert_eq!(m.tecla(Tecla::Aceptar, &f), Respuesta::Nada);
        assert_eq!(m.tecla(Tecla::Abajo, &f), Respuesta::Movida);
    }

    #[test]
    fn teclado_y_control() {
        assert_eq!(tecla_de_teclado("up", false), Some(Tecla::Arriba));
        assert_eq!(tecla_de_teclado("down", false), Some(Tecla::Abajo));
        assert_eq!(tecla_de_teclado("tab", false), Some(Tecla::Abajo));
        assert_eq!(tecla_de_teclado("tab", true), Some(Tecla::Arriba));
        assert_eq!(tecla_de_teclado("left", false), Some(Tecla::Izquierda));
        assert_eq!(tecla_de_teclado("right", false), Some(Tecla::Derecha));
        assert_eq!(tecla_de_teclado("enter", false), Some(Tecla::Aceptar));
        assert_eq!(tecla_de_teclado("space", false), Some(Tecla::Aceptar));
        assert_eq!(tecla_de_teclado("escape", false), Some(Tecla::Cerrar));
        assert_eq!(tecla_de_teclado("home", false), Some(Tecla::Primera));
        assert_eq!(tecla_de_teclado("end", false), Some(Tecla::Ultima));
        // H (abre/cierra), F-teclas y letras siguen su camino.
        for k in ["h", "f11", "f9", "a"] {
            assert_eq!(tecla_de_teclado(k, false), None, "{k}");
        }

        assert_eq!(teclas_de_mando(0), []);
        assert_eq!(teclas_de_mando(BUTTON_DPAD_UP), [Tecla::Arriba]);
        assert_eq!(teclas_de_mando(BUTTON_DPAD_LEFT), [Tecla::Izquierda]);
        assert_eq!(
            teclas_de_mando(BUTTON_CROSS | BUTTON_DPAD_DOWN),
            [Tecla::Abajo, Tecla::Aceptar],
            "primero se mueve, luego se usa"
        );
        assert_eq!(
            teclas_de_mando(BUTTON_MOON | BUTTON_CROSS),
            [Tecla::Cerrar],
            "○ gana"
        );
    }

    #[test]
    fn confirmar_con_segunda_pulsacion() {
        let t0 = Instant::now();
        let mut m = MenuStream::default();
        assert!(!m.confirmar_en(Accion::Reposo, t0), "la primera solo avisa");
        assert_eq!(m.pendiente_en(t0), Some(Accion::Reposo));
        assert!(m.confirmar_en(Accion::Reposo, t0 + Duration::from_secs(1)));
        assert_eq!(m.pendiente_en(t0), None, "confirmada, ya no espera");
        // Tarde: vuelve a pedir la segunda.
        assert!(!m.confirmar_en(Accion::Reposo, t0));
        assert_eq!(m.pendiente_en(t0 + CONFIRMAR), None, "caducó");
        assert!(!m.confirmar_en(Accion::Reposo, t0 + CONFIRMAR + Duration::from_millis(1)));
        // Otra acción no confirma la primera.
        let t1 = t0 + Duration::from_secs(20);
        assert!(!m.confirmar_en(Accion::Directo, t1));
        assert!(!m.confirmar_en(Accion::Reposo, t1));
        assert_eq!(m.pendiente_en(t1), Some(Accion::Reposo));
        // Cerrar el menú la olvida.
        m.al_cerrar();
        assert_eq!(m.pendiente_en(t1), None);
    }

    #[test]
    fn doble_clic_o_tecla_sostenida_no_confirman() {
        let t0 = Instant::now();
        let mut m = MenuStream::default();
        assert!(!m.confirmar_en(Accion::Reposo, t0));
        // Doble clic / autorrepetición: no cuenta y la espera sigue desde la primera.
        assert!(!m.confirmar_en(Accion::Reposo, t0 + Duration::from_millis(30)));
        assert!(!m.confirmar_en(Accion::Reposo, t0 + Duration::from_millis(399)));
        assert_eq!(
            m.pendiente_en(t0 + Duration::from_millis(399)),
            Some(Accion::Reposo)
        );
        assert!(m.confirmar_en(Accion::Reposo, t0 + CONFIRMAR_MIN));

        // La autorrepetición del teclado solo mueve.
        assert!(se_repite(Tecla::Arriba));
        assert!(se_repite(Tecla::Abajo));
        for t in [
            Tecla::Aceptar,
            Tecla::Izquierda,
            Tecla::Derecha,
            Tecla::Cerrar,
            Tecla::Primera,
            Tecla::Ultima,
        ] {
            assert!(!se_repite(t), "{t:?}");
        }
    }

    #[test]
    fn pulso_corto_de_los_botones() {
        let t0 = Instant::now();
        let mut m = MenuStream::default();
        assert_eq!(m.pulso_en(t0), 0);
        m.pulsar_en(BUTTON_PS, t0);
        assert_eq!(m.pulso_en(t0), BUTTON_PS);
        assert_eq!(m.pulso_en(t0 + Duration::from_millis(50)), BUTTON_PS);
        assert_eq!(m.pulso_en(t0 + chiaki_input::atajos::PULSO), 0, "se suelta");
        assert_eq!(m.pulso_en(t0), 0, "y no vuelve");
        m.pulsar_en(BUTTON_TOUCHPAD, t0);
        assert_eq!(m.pulso_en(t0), BUTTON_TOUCHPAD);
    }

    #[test]
    fn que_cierra_el_menu() {
        for a in [Accion::BotonPs, Accion::PanelTactil, Accion::Desconectar] {
            assert!(cierra_al_elegir(a, false), "{a:?}");
        }
        // Lo demás queda abierto para ver el valor nuevo o el aviso.
        for a in [
            Accion::RefrescarImagen,
            Accion::Clip,
            Accion::Microfono,
            Accion::Escala,
            Accion::PantallaCompleta,
            Accion::Estadisticas,
            Accion::Fluidez,
            Accion::SuperresAmd,
            Accion::RtxVsr,
            Accion::RtxHdr,
            Accion::Grabar,
            Accion::Directo,
            Accion::Streamer,
        ] {
            assert!(!cierra_al_elegir(a, false), "{a:?}");
            assert!(!cierra_al_elegir(a, true), "{a:?}");
        }
        // El reposo solo cuando se confirmó.
        assert!(!cierra_al_elegir(Accion::Reposo, false));
        assert!(cierra_al_elegir(Accion::Reposo, true));
    }

    #[test]
    fn titulos_de_grupo_traducidos() {
        for g in [
            Grupo::Consola,
            Grupo::Sonido,
            Grupo::Imagen,
            Grupo::Clips,
            Grupo::Extension(0),
            Grupo::Sesion,
        ] {
            assert!(!g.titulo().starts_with("stream.menu."), "{g:?} sin texto");
        }
    }

    /// Los comandos de las extensiones van después de «Clips y directo» y antes de la sesión, en
    /// un grupo por extensión con su nombre; el que está en gris se elige pero no se usa.
    #[test]
    fn comandos_de_las_extensiones() {
        let d = con_extensiones();
        let f = filas(&d);
        let titulos: Vec<(Grupo, String)> = (0..f.len())
            .filter(|&i| primera_del_grupo(&f, i))
            .map(|i| (f[i].grupo, titulo_de(&f[i])))
            .collect();
        let grupos: Vec<Grupo> = titulos.iter().map(|(g, _)| *g).collect();
        assert_eq!(
            grupos,
            [
                Grupo::Consola,
                Grupo::Sonido,
                Grupo::Imagen,
                Grupo::Clips,
                Grupo::Extension(1),
                Grupo::Extension(2),
                Grupo::Sesion
            ]
        );
        assert!(titulos[4].1.contains("Marcas") && titulos[5].1.contains("Otra"), "{titulos:?}");
        assert_ne!(titulos[4].1, "Marcas", "el título dice que es una extensión");
        assert!(!titulos[4].1.contains("stream.menu."));
        assert_eq!(f.last().map(|x| x.accion), Some(Accion::Desconectar));
        let i = f.iter().position(|x| x.accion == Accion::Extension(11)).unwrap();
        assert_eq!((f[i].texto.as_ref(), f[i].valor.as_str(), f[i].estado), ("Marcar", "3", EstadoFila::Comando));
        assert_eq!(f[i + 1].estado, EstadoFila::NoDisponible);
        assert!(!f[i].peligro && f[i].tecla.is_empty());
        let mut m = MenuStream { sel: i, ..Default::default() };
        assert_eq!(m.tecla(Tecla::Aceptar, &f), Respuesta::Elegir(Accion::Extension(11), Paso::Usar));
        assert_eq!(m.tecla(Tecla::Abajo, &f), Respuesta::Movida);
        assert_eq!(m.tecla(Tecla::Aceptar, &f), Respuesta::Nada, "en gris no se usa");
        assert_eq!(m.tecla(Tecla::Derecha, &f), Respuesta::Nada);
        assert!(!cierra_al_elegir(Accion::Extension(11), false), "queda abierto para ver el valor");
        // Sin extensiones, nada de eso.
        assert!(!filas(&datos()).iter().any(|x| matches!(x.grupo, Grupo::Extension(_))));
    }

    /// Las filas de las extensiones se dibujan como las de la app: con el título de su grupo
    /// encima y del mismo alto.
    #[gpui::test]
    fn se_dibujan_las_filas_de_las_extensiones(cx: &mut gpui::TestAppContext) {
        use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _};
        struct Lista(Vec<Fila>);
        impl Render for Lista {
            fn render(&mut self, _w: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
                let f = &self.0;
                div()
                    .w(px(ANCHO))
                    .flex()
                    .flex_col()
                    .children((0..f.len()).map(|i| fila_vista(&f[i], i, i == 0, primera_del_grupo(f, i))))
            }
        }
        // `debug_bounds` pide un `&'static str`.
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let f = filas(&con_extensiones());
        let i = f.iter().position(|x| x.accion == Accion::Extension(11)).unwrap();
        let (_, vcx) = cx.add_window_view(|_, _| Lista(f.clone()));
        vcx.run_until_parked();
        let fila = vcx.debug_bounds(sel(format!("stream-menu-fila-{i}"))).expect("sin la fila");
        assert_eq!(fila.size.height, px(ALTO_FILA));
        let titulo = vcx.debug_bounds(sel(format!("stream-menu-grupo-{i}"))).expect("sin el título del grupo");
        assert!(titulo.bottom() <= fila.top(), "el título va encima");
        assert!(vcx.debug_bounds(sel(format!("stream-menu-grupo-{}", i + 1))).is_none(), "uno por grupo");
        assert!(vcx.debug_bounds(sel(format!("stream-menu-grupo-{}", i + 2))).is_some(), "la otra extensión");
        let normal = vcx.debug_bounds("stream-menu-fila-0").unwrap();
        assert_eq!(normal.size, fila.size);
    }
}
