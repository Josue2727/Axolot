//! Extra: la pantalla táctil durante el juego (ver docs/TACTIL.md).
//!
//! - **Panel táctil**: la imagen hace de panel táctil del DualSense, hasta dos dedos. «Directo»
//!   pone el toque donde está el dedo (como chiaki-ng en la Steam Deck); «tipo trackpad» lo mueve
//!   desde donde quedó, como el trackpad de una laptop (como el modo relativo de Moonlight).
//!   Tocar (corto y sin moverse) es el clic del panel; tocar dos veces y dejar el dedo es el clic
//!   sostenido (el doble toque de chiaki-ng). Con una Xbox no hay panel táctil: no se usa.
//! - **Mando en pantalla**: botones, cruceta, palancas y gatillos semitransparentes sobre la
//!   imagen, varios dedos a la vez. Tocar dos veces una palanca y dejar el dedo es L3/R3. Se
//!   mueven y se agrandan con «Editar», y la disposición se guarda como perfil.
//!
//! Los toques llegan por una [`crate::tactil::zona`] que cubre la ventana (los botones de la
//! interfaz dibujados encima se quedan con los suyos). Lo que se toca sobre una pieza del mando es
//! del mando; el resto, del panel. El estado sale en cada tick con [`PantallaTactil::estado`]
//! hacia `chiaki_input::envio::Entrada::pantalla`. El mouse no se entera de nada de esto.

use std::time::{Duration, Instant};

use chiaki_core::controller::{
    ControllerState, BUTTON_BOX, BUTTON_CROSS, BUTTON_DPAD_DOWN, BUTTON_DPAD_LEFT,
    BUTTON_DPAD_RIGHT, BUTTON_DPAD_UP, BUTTON_L1, BUTTON_L3, BUTTON_MOON, BUTTON_OPTIONS,
    BUTTON_PS, BUTTON_PYRAMID, BUTTON_R1, BUTTON_R3, BUTTON_SHARE, BUTTON_TOUCHPAD,
};
use chiaki_i18n::t;
use chiaki_input::dualsense::{PS_TOUCHPAD_MAXX, PS_TOUCHPAD_MAXY};
use chiaki_settings::settings::{MandoEnPantalla, PantallaEnJuego, Settings};
use gpui::{TouchEvent, TouchId, TouchPhase};

/// Un toque que no se movió más que esto (px) y duró menos que [`TOQUE_CORTO`] es un «tocar».
const QUIETO: f32 = 10.0;
const TOQUE_CORTO: Duration = Duration::from_millis(250);
/// Entre dos toques de un doble toque.
const DOBLE_TOQUE: Duration = Duration::from_millis(300);
/// Lo que dura el clic del panel al tocar.
const PULSO_CLIC: Duration = Duration::from_millis(100);
/// Cada cuánto se mira si hay un mando conectado (modo automático del mando en pantalla).
const CADA_CUANTO_MANDOS: Duration = Duration::from_secs(1);

/// La zona de la ventana que se toca (px lógicos).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Area {
    /// La unidad de tamaño de las piezas: un décimo del lado corto.
    fn unidad(&self) -> f32 {
        self.w.min(self.h) / 10.0
    }

    fn de_bounds(b: gpui::Bounds<gpui::Pixels>) -> Self {
        Area {
            x: f32::from(b.origin.x),
            y: f32::from(b.origin.y),
            w: f32::from(b.size.width),
            h: f32::from(b.size.height),
        }
    }
}

fn punto(ev: &TouchEvent) -> (f32, f32) {
    (f32::from(ev.position.x), f32::from(ev.position.y))
}

/// ¿No aprieta ni toca nada?
fn neutro(s: &ControllerState) -> bool {
    s.buttons == 0
        && s.l2_state == 0
        && s.r2_state == 0
        && (s.left_x, s.left_y, s.right_x, s.right_y) == (0, 0, 0, 0)
        && s.touches.iter().all(|t| t.id < 0)
}

fn distancia(a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

// ---------------------------------------------------------------------------
// Mando en pantalla: piezas y disposición
// ---------------------------------------------------------------------------

/// Una pieza del mando en pantalla.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Pieza {
    Cruz,
    PalancaIzq,
    PalancaDer,
    /// △ ○ ✕ □ (Y B A X con una Xbox).
    Botones,
    L1,
    L2,
    R1,
    R2,
    /// Create (Vista con una Xbox).
    Create,
    /// Options (Menú con una Xbox).
    Options,
    Ps,
    /// El clic del panel táctil.
    Panel,
}

pub(crate) const PIEZAS: [Pieza; 12] = [
    Pieza::Cruz,
    Pieza::PalancaIzq,
    Pieza::PalancaDer,
    Pieza::Botones,
    Pieza::L1,
    Pieza::L2,
    Pieza::R1,
    Pieza::R2,
    Pieza::Create,
    Pieza::Options,
    Pieza::Ps,
    Pieza::Panel,
];

impl Pieza {
    /// El nombre guardado en la disposición.
    fn clave(self) -> &'static str {
        match self {
            Pieza::Cruz => "cruz",
            Pieza::PalancaIzq => "palanca_izq",
            Pieza::PalancaDer => "palanca_der",
            Pieza::Botones => "botones",
            Pieza::L1 => "l1",
            Pieza::L2 => "l2",
            Pieza::R1 => "r1",
            Pieza::R2 => "r2",
            Pieza::Create => "create",
            Pieza::Options => "options",
            Pieza::Ps => "ps",
            Pieza::Panel => "panel",
        }
    }

    /// Ancho y alto en unidades ([`Area::unidad`]).
    fn tamano(self) -> (f32, f32) {
        match self {
            Pieza::Cruz => (2.6, 2.6),
            Pieza::PalancaIzq | Pieza::PalancaDer => (2.8, 2.8),
            Pieza::Botones => (3.0, 3.0),
            Pieza::L1 | Pieza::L2 | Pieza::R1 | Pieza::R2 => (1.7, 0.9),
            Pieza::Create | Pieza::Options | Pieza::Ps => (0.9, 0.9),
            Pieza::Panel => (1.8, 0.9),
        }
    }

    /// Dónde va de fábrica (centro, en fracciones del área): las palancas y los botones abajo a
    /// los lados como en Moonlight, los gatillos arriba y los botones chicos al centro.
    fn de_fabrica(self) -> (f32, f32) {
        match self {
            Pieza::L2 => (0.08, 0.20),
            Pieza::L1 => (0.08, 0.32),
            Pieza::R2 => (0.92, 0.20),
            Pieza::R1 => (0.92, 0.32),
            Pieza::PalancaIzq => (0.12, 0.56),
            Pieza::Cruz => (0.31, 0.85),
            Pieza::Botones => (0.88, 0.56),
            Pieza::PalancaDer => (0.69, 0.85),
            Pieza::Create => (0.38, 0.14),
            Pieza::Panel => (0.50, 0.14),
            Pieza::Options => (0.62, 0.14),
            Pieza::Ps => (0.50, 0.90),
        }
    }

    fn es_palanca(self) -> bool {
        matches!(self, Pieza::PalancaIzq | Pieza::PalancaDer)
    }
}

/// Una pieza en su lugar: centro en fracciones del área y su escala.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Colocada {
    pub pieza: Pieza,
    pub x: f32,
    pub y: f32,
    pub escala: f32,
}

impl Colocada {
    /// Centro, ancho y alto en px dentro de `area`.
    pub(crate) fn caja(&self, area: Area) -> ((f32, f32), f32, f32) {
        let u = area.unidad() * self.escala;
        let (w, h) = self.pieza.tamano();
        ((area.x + self.x * area.w, area.y + self.y * area.h), w * u, h * u)
    }

    fn contiene(&self, p: (f32, f32), area: Area) -> bool {
        let ((cx, cy), w, h) = self.caja(area);
        (p.0 - cx).abs() <= w / 2.0 && (p.1 - cy).abs() <= h / 2.0
    }
}

pub(crate) const ESCALA_MIN: f32 = 0.5;
pub(crate) const ESCALA_MAX: f32 = 2.0;

/// Dónde está cada pieza del mando en pantalla.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Disposicion(pub Vec<Colocada>);

impl Default for Disposicion {
    fn default() -> Self {
        Self::de_fabrica()
    }
}

impl Disposicion {
    pub(crate) fn de_fabrica() -> Self {
        Disposicion(
            PIEZAS
                .iter()
                .map(|&pieza| {
                    let (x, y) = pieza.de_fabrica();
                    Colocada { pieza, x, y, escala: 1.0 }
                })
                .collect(),
        )
    }

    /// Lo guardado: `pieza:x:y:escala` separados por `;`. Lo que no se entiende se ignora y las
    /// piezas que faltan quedan de fábrica.
    pub(crate) fn leer(texto: &str) -> Self {
        let mut d = Self::de_fabrica();
        for parte in texto.split(';') {
            let campos: Vec<&str> = parte.trim().split(':').collect();
            let [clave, x, y, escala] = campos.as_slice() else { continue };
            let Some(c) = d.0.iter_mut().find(|c| c.pieza.clave() == *clave) else { continue };
            let (Ok(x), Ok(y), Ok(escala)) = (x.parse::<f32>(), y.parse::<f32>(), escala.parse::<f32>())
            else {
                continue;
            };
            if x.is_finite() && y.is_finite() && escala.is_finite() {
                c.x = x.clamp(0.0, 1.0);
                c.y = y.clamp(0.0, 1.0);
                c.escala = escala.clamp(ESCALA_MIN, ESCALA_MAX);
            }
        }
        d
    }

    pub(crate) fn escribir(&self) -> String {
        self.0
            .iter()
            .map(|c| format!("{}:{:.3}:{:.3}:{:.2}", c.pieza.clave(), c.x, c.y, c.escala))
            .collect::<Vec<_>>()
            .join(";")
    }

    /// La pieza bajo `p` (la de más arriba si se pisan).
    pub(crate) fn pieza_en(&self, p: (f32, f32), area: Area) -> Option<usize> {
        self.0.iter().rposition(|c| c.contiene(p, area))
    }
}

// ---------------------------------------------------------------------------
// Panel táctil
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct DedoPanel {
    id: TouchId,
    /// El id del toque en el `ControllerState`.
    ds: u8,
    inicio: Instant,
    origen: (f32, f32),
    ultimo: (f32, f32),
    /// Posición en el panel (0..=PS_TOUCHPAD_MAX*).
    pad: (f32, f32),
    movido: bool,
    /// Doble toque sostenido: clic mientras el dedo siga.
    clic: bool,
}

#[derive(Clone, Debug)]
struct Panel {
    toques: ControllerState,
    dedos: Vec<DedoPanel>,
    /// Modo trackpad: dónde quedó el toque.
    cursor: (f32, f32),
    ultimo_tocar: Option<Instant>,
    /// Clic al tocar: hasta cuándo y dónde.
    pulso: Option<(Instant, (u16, u16))>,
}

impl Default for Panel {
    fn default() -> Self {
        Panel {
            toques: ControllerState::default(),
            dedos: Vec::new(),
            cursor: (f32::from(PS_TOUCHPAD_MAXX) / 2.0, f32::from(PS_TOUCHPAD_MAXY) / 2.0),
            ultimo_tocar: None,
            pulso: None,
        }
    }
}

fn al_panel(p: (f32, f32)) -> (u16, u16) {
    (
        p.0.round().clamp(0.0, f32::from(PS_TOUCHPAD_MAXX)) as u16,
        p.1.round().clamp(0.0, f32::from(PS_TOUCHPAD_MAXY)) as u16,
    )
}

impl Panel {
    /// Cuántas unidades del panel son un px de la pantalla.
    fn escala(area: Area) -> (f32, f32) {
        (
            f32::from(PS_TOUCHPAD_MAXX) / area.w.max(1.0),
            f32::from(PS_TOUCHPAD_MAXY) / area.h.max(1.0),
        )
    }

    fn empezar(&mut self, id: TouchId, p: (f32, f32), area: Area, trackpad: bool, ahora: Instant) -> bool {
        let (kx, ky) = Self::escala(area);
        let pad = if !trackpad {
            ((p.0 - area.x) * kx, (p.1 - area.y) * ky)
        } else if let Some(primero) = self.dedos.first() {
            // El segundo dedo, a la misma distancia del primero que en la pantalla.
            (primero.pad.0 + (p.0 - primero.ultimo.0) * kx, primero.pad.1 + (p.1 - primero.ultimo.1) * ky)
        } else {
            self.cursor
        };
        let (x, y) = al_panel(pad);
        let ds = self.toques.start_touch(x, y);
        if ds < 0 {
            return false;
        }
        let clic = self.dedos.is_empty()
            && self.ultimo_tocar.is_some_and(|t| ahora.saturating_duration_since(t) <= DOBLE_TOQUE);
        self.dedos.push(DedoPanel {
            id,
            ds: ds as u8,
            inicio: ahora,
            origen: p,
            ultimo: p,
            pad: (f32::from(x), f32::from(y)),
            movido: false,
            clic,
        });
        true
    }

    fn mover(&mut self, id: TouchId, p: (f32, f32), area: Area, trackpad: bool) {
        let (kx, ky) = Self::escala(area);
        let Some(d) = self.dedos.iter_mut().find(|d| d.id == id) else { return };
        let pad = if trackpad {
            (d.pad.0 + (p.0 - d.ultimo.0) * kx, d.pad.1 + (p.1 - d.ultimo.1) * ky)
        } else {
            ((p.0 - area.x) * kx, (p.1 - area.y) * ky)
        };
        let (x, y) = al_panel(pad);
        d.pad = (f32::from(x), f32::from(y));
        d.ultimo = p;
        d.movido |= distancia(p, d.origen) > QUIETO;
        self.toques.set_touch_pos(d.ds, x, y);
    }

    fn terminar(&mut self, id: TouchId, cancelado: bool, ahora: Instant) {
        let Some(i) = self.dedos.iter().position(|d| d.id == id) else { return };
        let d = self.dedos.remove(i);
        self.toques.stop_touch(d.ds);
        if self.dedos.is_empty() {
            self.cursor = d.pad;
        }
        let corto = ahora.saturating_duration_since(d.inicio) <= TOQUE_CORTO;
        if !cancelado && !d.movido && corto && !d.clic {
            self.pulso = Some((ahora + PULSO_CLIC, al_panel(d.pad)));
            self.ultimo_tocar = Some(ahora);
        } else {
            self.ultimo_tocar = None;
        }
    }

    fn estado(&self, ahora: Instant) -> ControllerState {
        let mut s = self.toques;
        if self.dedos.iter().any(|d| d.clic) {
            s.buttons |= BUTTON_TOUCHPAD;
        }
        if let Some((hasta, (x, y))) = self.pulso {
            if ahora < hasta {
                // Mientras dura el clic, el dedo sigue apoyado donde tocó (como al apretar el
                // panel de verdad).
                s.buttons |= BUTTON_TOUCHPAD;
                if self.dedos.is_empty() {
                    s.start_touch(x, y);
                }
            }
        }
        s
    }
}

// ---------------------------------------------------------------------------
// Mando en pantalla: dedos
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct DedoMando {
    id: TouchId,
    /// Índice en la disposición.
    pieza: usize,
    pos: (f32, f32),
    inicio: Instant,
    origen: (f32, f32),
    /// L3/R3 (doble toque en una palanca).
    clic3: bool,
}

#[derive(Clone, Debug, Default)]
struct DedosMando {
    dedos: Vec<DedoMando>,
    /// Último toque corto en cada palanca (izquierda, derecha).
    tocar_palanca: [Option<Instant>; 2],
}

fn lado(p: Pieza) -> usize {
    usize::from(p == Pieza::PalancaDer)
}

/// Lo que hace un dedo sobre una pieza.
fn aporte(c: &Colocada, pos: (f32, f32), clic3: bool, area: Area, s: &mut ControllerState) {
    let ((cx, cy), w, h) = c.caja(area);
    let dx = (pos.0 - cx) / (w / 2.0).max(1.0);
    let dy = (pos.1 - cy) / (h / 2.0).max(1.0);
    let largo = dx.hypot(dy);
    match c.pieza {
        Pieza::Cruz => {
            // Ocho direcciones; el centro no aprieta nada.
            if largo >= 0.25 {
                if dx.abs() > 0.38 * largo {
                    s.buttons |= if dx < 0.0 { BUTTON_DPAD_LEFT } else { BUTTON_DPAD_RIGHT };
                }
                if dy.abs() > 0.38 * largo {
                    s.buttons |= if dy < 0.0 { BUTTON_DPAD_UP } else { BUTTON_DPAD_DOWN };
                }
            }
        }
        Pieza::PalancaIzq | Pieza::PalancaDer => {
            let k = if largo > 1.0 { 1.0 / largo } else { 1.0 };
            let x = (dx * k * 32767.0).round() as i16;
            let y = (dy * k * 32767.0).round() as i16;
            if c.pieza == Pieza::PalancaIzq {
                s.left_x = x;
                s.left_y = y;
                if clic3 {
                    s.buttons |= BUTTON_L3;
                }
            } else {
                s.right_x = x;
                s.right_y = y;
                if clic3 {
                    s.buttons |= BUTTON_R3;
                }
            }
        }
        Pieza::Botones => {
            s.buttons |= if dx.abs() > dy.abs() {
                if dx > 0.0 { BUTTON_MOON } else { BUTTON_BOX }
            } else if dy > 0.0 {
                BUTTON_CROSS
            } else {
                BUTTON_PYRAMID
            };
        }
        Pieza::L1 => s.buttons |= BUTTON_L1,
        Pieza::R1 => s.buttons |= BUTTON_R1,
        Pieza::L2 => s.l2_state = u8::MAX,
        Pieza::R2 => s.r2_state = u8::MAX,
        Pieza::Create => s.buttons |= BUTTON_SHARE,
        Pieza::Options => s.buttons |= BUTTON_OPTIONS,
        Pieza::Ps => s.buttons |= BUTTON_PS,
        Pieza::Panel => s.buttons |= BUTTON_TOUCHPAD,
    }
}

// ---------------------------------------------------------------------------
// Edición
// ---------------------------------------------------------------------------

/// «Editar»: se mueven las piezas (arrastrar) y se cambia su tamaño (− y +).
#[derive(Clone, Debug)]
pub(crate) struct Edicion {
    pub disposicion: Disposicion,
    pub elegida: Option<usize>,
    arrastre: Option<(TouchId, (f32, f32))>,
}

impl Edicion {
    fn nueva(d: &Disposicion) -> Self {
        Edicion { disposicion: d.clone(), elegida: None, arrastre: None }
    }

    /// Un dedo (o el mouse, con un id propio) en la edición.
    pub(crate) fn tocar(&mut self, id: TouchId, fase: TouchPhase, p: (f32, f32), area: Area) {
        match fase {
            TouchPhase::Started => {
                if self.arrastre.is_some() {
                    return;
                }
                self.elegida = self.disposicion.pieza_en(p, area);
                if self.elegida.is_some() {
                    self.arrastre = Some((id, p));
                }
            }
            TouchPhase::Moved => {
                let (Some((aid, antes)), Some(i)) = (self.arrastre, self.elegida) else { return };
                if aid != id {
                    return;
                }
                let c = &mut self.disposicion.0[i];
                c.x = (c.x + (p.0 - antes.0) / area.w.max(1.0)).clamp(0.0, 1.0);
                c.y = (c.y + (p.1 - antes.1) / area.h.max(1.0)).clamp(0.0, 1.0);
                self.arrastre = Some((id, p));
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                if self.arrastre.is_some_and(|(aid, _)| aid == id) {
                    self.arrastre = None;
                }
            }
        }
    }

    /// Agranda (`paso` > 0) o achica la pieza elegida.
    pub(crate) fn escalar(&mut self, paso: f32) {
        if let Some(c) = self.elegida.and_then(|i| self.disposicion.0.get_mut(i)) {
            c.escala = ((c.escala + paso) * 10.0).round() / 10.0;
            c.escala = c.escala.clamp(ESCALA_MIN, ESCALA_MAX);
        }
    }
}

// ---------------------------------------------------------------------------
// Todo junto
// ---------------------------------------------------------------------------

/// De quién es cada dedo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dueno {
    Panel,
    Mando,
}

/// La pantalla táctil de un stream (vive en `StreamUiState`).
#[derive(Clone, Debug)]
pub(crate) struct PantallaTactil {
    pub modo: PantallaEnJuego,
    pub modo_mando: MandoEnPantalla,
    /// 0.1–1.
    pub opacidad: f32,
    pub disposicion: Disposicion,
    /// El perfil en uso (vacío: de fábrica).
    pub perfil: String,
    pub xbox: bool,
    /// Se tocó la pantalla en este stream (modo automático del mando en pantalla).
    pub tocada: bool,
    pub hay_mando_fisico: bool,
    mandos_mirados: Option<Instant>,
    pub edicion: Option<Edicion>,
    area: Option<Area>,
    duenos: Vec<(TouchId, Dueno)>,
    panel: Panel,
    mando: DedosMando,
}

impl Default for PantallaTactil {
    fn default() -> Self {
        PantallaTactil {
            modo: PantallaEnJuego::default(),
            modo_mando: MandoEnPantalla::default(),
            opacidad: f32::from(chiaki_settings::settings::OPACIDAD_POR_DEFECTO) / 100.0,
            disposicion: Disposicion::de_fabrica(),
            perfil: String::new(),
            xbox: false,
            tocada: false,
            hay_mando_fisico: false,
            mandos_mirados: None,
            edicion: None,
            area: None,
            duenos: Vec::new(),
            panel: Panel::default(),
            mando: DedosMando::default(),
        }
    }
}

impl PantallaTactil {
    pub(crate) fn desde_ajustes(s: &Settings, xbox: bool) -> Self {
        let perfil = s.perfil_mando_pantalla();
        let disposicion = s
            .perfiles_mando_pantalla()
            .into_iter()
            .find(|(nombre, _)| *nombre == perfil)
            .map(|(_, d)| Disposicion::leer(&d))
            .unwrap_or_default();
        PantallaTactil {
            modo: s.pantalla_en_juego(),
            modo_mando: s.mando_en_pantalla(),
            opacidad: f32::from(s.mando_en_pantalla_opacidad()) / 100.0,
            disposicion,
            perfil,
            xbox,
            ..Default::default()
        }
    }

    /// ¿La imagen hace de panel táctil?
    pub(crate) fn panel_activo(&self) -> bool {
        self.modo != PantallaEnJuego::Nada && !self.xbox
    }

    /// ¿Se ve el mando en pantalla?
    pub(crate) fn mando_visible(&self) -> bool {
        self.edicion.is_some()
            || match self.modo_mando {
                MandoEnPantalla::Siempre => true,
                MandoEnPantalla::Nunca => false,
                MandoEnPantalla::Automatico => self.tocada && !self.hay_mando_fisico,
            }
    }

    /// ¿Hay que mirar ahora si hay un mando conectado? (como mucho una vez por segundo).
    pub(crate) fn toca_mirar_mandos(&mut self, ahora: Instant) -> bool {
        if self.modo_mando != MandoEnPantalla::Automatico {
            return false;
        }
        let toca = self
            .mandos_mirados
            .is_none_or(|t| ahora.saturating_duration_since(t) >= CADA_CUANTO_MANDOS);
        if toca {
            self.mandos_mirados = Some(ahora);
        }
        toca
    }

    /// La disposición que se ve (la de la edición mientras se edita).
    pub(crate) fn disposicion_visible(&self) -> &Disposicion {
        self.edicion.as_ref().map_or(&self.disposicion, |e| &e.disposicion)
    }

    /// Un toque sobre la capa (ya tomado por la zona).
    pub(crate) fn tocar(&mut self, ev: &TouchEvent, area: Area, ahora: Instant) {
        let p = punto(ev);
        self.area = Some(area);
        self.tocada = true;
        if let Some(edicion) = self.edicion.as_mut() {
            edicion.tocar(ev.id, ev.phase, p, area);
            return;
        }
        let trackpad = self.modo == PantallaEnJuego::PanelTrackpad;
        match ev.phase {
            TouchPhase::Started => {
                let pieza = if self.mando_visible() { self.disposicion.pieza_en(p, area) } else { None };
                if let Some(pieza) = pieza {
                    let es_palanca = self.disposicion.0[pieza].pieza.es_palanca();
                    let l = lado(self.disposicion.0[pieza].pieza);
                    let clic3 = es_palanca
                        && self.mando.tocar_palanca[l]
                            .is_some_and(|t| ahora.saturating_duration_since(t) <= DOBLE_TOQUE);
                    self.mando.dedos.push(DedoMando { id: ev.id, pieza, pos: p, inicio: ahora, origen: p, clic3 });
                    self.duenos.push((ev.id, Dueno::Mando));
                } else if self.panel_activo() && self.panel.empezar(ev.id, p, area, trackpad, ahora) {
                    self.duenos.push((ev.id, Dueno::Panel));
                }
            }
            TouchPhase::Moved => match self.dueno(ev.id) {
                Some(Dueno::Panel) => self.panel.mover(ev.id, p, area, trackpad),
                Some(Dueno::Mando) => {
                    if let Some(d) = self.mando.dedos.iter_mut().find(|d| d.id == ev.id) {
                        d.pos = p;
                    }
                }
                None => {}
            },
            TouchPhase::Ended | TouchPhase::Cancelled => {
                let cancelado = ev.phase == TouchPhase::Cancelled;
                match self.dueno(ev.id) {
                    Some(Dueno::Panel) => self.panel.terminar(ev.id, cancelado, ahora),
                    Some(Dueno::Mando) => {
                        if let Some(i) = self.mando.dedos.iter().position(|d| d.id == ev.id) {
                            let d = self.mando.dedos.remove(i);
                            let pieza = self.disposicion.0[d.pieza].pieza;
                            if pieza.es_palanca() {
                                let tocar = !cancelado
                                    && !d.clic3
                                    && ahora.saturating_duration_since(d.inicio) <= TOQUE_CORTO
                                    && distancia(d.pos, d.origen) <= QUIETO;
                                self.mando.tocar_palanca[lado(pieza)] = tocar.then_some(ahora);
                            }
                        }
                    }
                    None => {}
                }
                self.duenos.retain(|(id, _)| *id != ev.id);
            }
        }
    }

    fn dueno(&self, id: TouchId) -> Option<Dueno> {
        self.duenos.iter().find(|(i, _)| *i == id).map(|(_, d)| *d)
    }

    /// La capa ya no está (menú abierto, fin del stream): se sueltan todos los dedos.
    pub(crate) fn soltar_todo(&mut self) {
        self.duenos.clear();
        self.mando.dedos.clear();
        self.panel.dedos.clear();
        self.panel.toques = ControllerState::default();
        self.panel.pulso = None;
    }

    /// ¿Qué pieza aprieta algún dedo? (para dibujarla apretada).
    pub(crate) fn apretada(&self, indice: usize) -> bool {
        self.mando.dedos.iter().any(|d| d.pieza == indice)
    }

    /// Dónde está la palanca `indice` (−1..1), si hay un dedo en ella.
    pub(crate) fn palanca(&self, indice: usize) -> Option<(f32, f32)> {
        let area = self.area?;
        let d = self.mando.dedos.iter().find(|d| d.pieza == indice)?;
        let ((cx, cy), w, h) = self.disposicion.0.get(indice)?.caja(area);
        let (dx, dy) = ((d.pos.0 - cx) / (w / 2.0).max(1.0), (d.pos.1 - cy) / (h / 2.0).max(1.0));
        let largo = dx.hypot(dy);
        let k = if largo > 1.0 { 1.0 / largo } else { 1.0 };
        Some((dx * k, dy * k))
    }

    /// Lo que la pantalla le manda a la consola ahora (`None`: nada).
    pub(crate) fn estado(&self, ahora: Instant) -> Option<ControllerState> {
        if self.edicion.is_some() {
            return None;
        }
        let mut s = if self.panel_activo() { self.panel.estado(ahora) } else { ControllerState::default() };
        if let Some(area) = self.area {
            for d in &self.mando.dedos {
                if let Some(c) = self.disposicion.0.get(d.pieza) {
                    aporte(c, d.pos, d.clic3, area, &mut s);
                }
            }
        }
        (!neutro(&s)).then_some(s)
    }

    /// Empieza a editar la disposición.
    pub(crate) fn editar(&mut self) {
        self.soltar_todo();
        self.edicion = Some(Edicion::nueva(&self.disposicion));
    }
}

/// Guarda la disposición editada en el perfil en uso (o en uno nuevo si se usaba la de fábrica)
/// y termina la edición.
pub(crate) fn guardar_edicion(p: &mut PantallaTactil, s: &mut Settings) {
    let Some(edicion) = p.edicion.take() else { return };
    p.disposicion = edicion.disposicion;
    let mut perfiles = s.perfiles_mando_pantalla();
    let texto = p.disposicion.escribir();
    if let Some(perfil) = perfiles.iter_mut().find(|(nombre, _)| *nombre == p.perfil) {
        perfil.1 = texto;
    } else {
        let mut n = perfiles.len() + 1;
        let nombre = loop {
            let nombre = t!("tactil.perfil_n", n = n);
            if !perfiles.iter().any(|(otro, _)| *otro == nombre) {
                break nombre;
            }
            n += 1;
        };
        perfiles.push((nombre.clone(), texto));
        p.perfil = nombre;
    }
    s.set_perfiles_mando_pantalla(&perfiles);
    s.set_perfil_mando_pantalla(p.perfil.clone());
    if let Err(e) = s.save() {
        tracing::warn!("on-screen controller: could not save the layout: {e}");
    }
}

// ---------------------------------------------------------------------------
// Vista
// ---------------------------------------------------------------------------

use gpui::{
    div, prelude::FluentBuilder as _, px, AnyElement, App, DispatchPhase, HitboxBehavior, Hsla,
    IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _,
    Styled as _, Window,
};

use super::state::StreamUiState;
use crate::components::{Button, ButtonVariant};
use crate::theme;

/// El id que usa el mouse en la edición (los dedos nunca llegan a tanto).
const ID_MOUSE: TouchId = TouchId(u64::MAX);

/// La capa táctil del stream, o `None` si no hace falta (los toques manejan la interfaz como
/// siempre). `bloqueada`: el menú rápido o un diálogo están abiertos.
pub(super) fn capa(window: &mut Window, cx: &mut App, bloqueada: bool) -> Option<AnyElement> {
    if !cx.has_global::<StreamUiState>() {
        return None;
    }
    let ahora = Instant::now();
    let tocada = window.last_pointer_was_touch();
    let mirar = cx.global_mut::<StreamUiState>().pantalla.toca_mirar_mandos(ahora);
    if mirar {
        let hay = !cx.global::<StreamUiState>().backend.controllers().devices().is_empty();
        cx.global_mut::<StreamUiState>().pantalla.hay_mando_fisico = hay;
    }
    let p = &mut cx.global_mut::<StreamUiState>().pantalla;
    if tocada {
        p.tocada = true;
    }
    let editando = p.edicion.is_some();
    if (bloqueada && !editando) || !(p.panel_activo() || p.mando_visible()) {
        p.soltar_todo();
        return None;
    }
    let p = p.clone();
    let vp = window.viewport_size();
    let area = Area { x: 0.0, y: 0.0, w: f32::from(vp.width), h: f32::from(vp.height) };

    let zona = crate::tactil::zona("stream-pantalla-tactil", window, cx, |ev, bounds, window, cx| {
        if !cx.has_global::<StreamUiState>() {
            return;
        }
        cx.global_mut::<StreamUiState>()
            .pantalla
            .tocar(ev, Area::de_bounds(bounds), Instant::now());
        window.refresh();
    })
    .absolute()
    .inset_0();

    let mut capa = div().absolute().inset_0().child(zona);
    if editando {
        capa = capa.child(mouse_en_edicion());
    }
    if p.mando_visible() {
        let disposicion = p.disposicion_visible();
        let elegida = p.edicion.as_ref().and_then(|e| e.elegida);
        for (i, c) in disposicion.0.iter().enumerate() {
            capa = capa.child(pieza_vista(&p, i, c, area, elegida == Some(i)));
        }
    }
    capa = capa.child(if editando { barra_edicion(&p, area) } else { boton_editar(&p) });
    Some(capa.into_any_element())
}

/// En la edición, también con el mouse (arrastrar las piezas).
fn mouse_en_edicion() -> impl IntoElement {
    gpui::canvas(
        |bounds, window, _cx| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        |bounds, hitbox, window, _cx| {
            let area = Area::de_bounds(bounds);
            let con = move |fase: TouchPhase, pos: gpui::Point<gpui::Pixels>, cx: &mut App| {
                if !cx.has_global::<StreamUiState>() {
                    return;
                }
                if let Some(e) = cx.global_mut::<StreamUiState>().pantalla.edicion.as_mut() {
                    e.tocar(ID_MOUSE, fase, (f32::from(pos.x), f32::from(pos.y)), area);
                }
            };
            window.on_mouse_event(move |ev: &MouseDownEvent, fase, window, cx| {
                // Lo de encima (la barra de la edición) se queda con sus clics.
                if fase == DispatchPhase::Bubble && ev.button == MouseButton::Left && hitbox.is_topmost(window) {
                    con(TouchPhase::Started, ev.position, cx);
                    window.refresh();
                }
            });
            window.on_mouse_event(move |ev: &MouseMoveEvent, fase, window, cx| {
                if fase == DispatchPhase::Bubble && ev.pressed_button == Some(MouseButton::Left) {
                    con(TouchPhase::Moved, ev.position, cx);
                    window.refresh();
                }
            });
            window.on_mouse_event(move |ev: &MouseUpEvent, fase, window, cx| {
                if fase == DispatchPhase::Bubble && ev.button == MouseButton::Left {
                    con(TouchPhase::Ended, ev.position, cx);
                    window.refresh();
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

fn blanco(alfa: f32) -> Hsla {
    gpui::white().opacity(alfa)
}

/// Una pieza dibujada (sin nada que se toque: los toques los maneja la zona).
fn pieza_vista(p: &PantallaTactil, i: usize, c: &Colocada, area: Area, elegida: bool) -> AnyElement {
    let ((cx, cy), w, h) = c.caja(area);
    let alfa = p.opacidad;
    let apretada = p.apretada(i);
    let fondo = if apretada { theme::accent().opacity(alfa) } else { gpui::black().opacity(alfa * 0.5) };
    let borde = if elegida { theme::accent() } else { blanco(alfa) };
    let texto = blanco((alfa + 0.25).min(1.0));
    let redonda = !matches!(c.pieza, Pieza::L1 | Pieza::L2 | Pieza::R1 | Pieza::R2 | Pieza::Panel);
    let base = div()
        .absolute()
        .left(px(cx - w / 2.0))
        .top(px(cy - h / 2.0))
        .w(px(w))
        .h(px(h))
        .flex()
        .items_center()
        .justify_center()
        .border_color(borde)
        .when(elegida, |el| el.border_2())
        .when(!elegida, |el| el.border_1())
        .text_color(texto)
        .when(redonda, |el| el.rounded_full())
        .when(!redonda, |el| el.rounded(px(h / 2.0)));
    let chico = (h * 0.4).max(10.0);
    match c.pieza {
        Pieza::PalancaIzq | Pieza::PalancaDer => {
            let perilla = w * 0.45;
            let (dx, dy) = p.palanca(i).unwrap_or((0.0, 0.0));
            let radio = (w - perilla) / 2.0;
            base.bg(gpui::black().opacity(alfa * 0.35))
                .child(
                    div()
                        .absolute()
                        .left(px(w / 2.0 - perilla / 2.0 + dx * radio - 1.0))
                        .top(px(h / 2.0 - perilla / 2.0 + dy * radio - 1.0))
                        .size(px(perilla))
                        .rounded_full()
                        .bg(fondo)
                        .border_1()
                        .border_color(blanco(alfa)),
                )
                .into_any_element()
        }
        Pieza::Botones => {
            let b = w * 0.34;
            let (arriba, derecha, abajo, izquierda) =
                if p.xbox { ("Y", "B", "A", "X") } else { ("△", "○", "✕", "□") };
            let boton = |etiqueta: &'static str, ox: f32, oy: f32| {
                div()
                    .absolute()
                    .left(px(w / 2.0 - b / 2.0 + ox * w * 0.32 - 1.0))
                    .top(px(h / 2.0 - b / 2.0 + oy * h * 0.32 - 1.0))
                    .size(px(b))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(gpui::black().opacity(alfa * 0.5))
                    .border_1()
                    .border_color(blanco(alfa))
                    .text_size(px(b * 0.5))
                    .child(etiqueta)
            };
            base.when(apretada, |el| el.bg(theme::accent().opacity(alfa * 0.4)))
                .child(boton(arriba, 0.0, -1.0))
                .child(boton(derecha, 1.0, 0.0))
                .child(boton(abajo, 0.0, 1.0))
                .child(boton(izquierda, -1.0, 0.0))
                .into_any_element()
        }
        Pieza::Cruz => {
            let flecha = |etiqueta: &'static str, ox: f32, oy: f32| {
                let t = w * 0.3;
                div()
                    .absolute()
                    .left(px(w / 2.0 - t / 2.0 + ox * w * 0.32 - 1.0))
                    .top(px(h / 2.0 - t / 2.0 + oy * h * 0.32 - 1.0))
                    .size(px(t))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(t * 0.6))
                    .child(etiqueta)
            };
            base.bg(fondo)
                .child(flecha("▲", 0.0, -1.0))
                .child(flecha("▶", 1.0, 0.0))
                .child(flecha("▼", 0.0, 1.0))
                .child(flecha("◀", -1.0, 0.0))
                .into_any_element()
        }
        _ => {
            let etiqueta: &'static str = match (c.pieza, p.xbox) {
                (Pieza::L1, false) => "L1",
                (Pieza::L2, false) => "L2",
                (Pieza::R1, false) => "R1",
                (Pieza::R2, false) => "R2",
                (Pieza::L1, true) => "LB",
                (Pieza::L2, true) => "LT",
                (Pieza::R1, true) => "RB",
                (Pieza::R2, true) => "RT",
                (Pieza::Create, _) => "⧉",
                (Pieza::Options, _) => "≡",
                (Pieza::Ps, false) => "PS",
                (Pieza::Ps, true) => "X",
                _ => "▭",
            };
            base.bg(fondo).text_size(px(chico)).child(etiqueta).into_any_element()
        }
    }
}

/// «Editar», arriba al centro (solo con el mando en pantalla a la vista).
fn boton_editar(p: &PantallaTactil) -> AnyElement {
    if !p.mando_visible() {
        return div().into_any_element();
    }
    div()
        .absolute()
        .top_4()
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            Button::new("tactil-editar", t!("tactil.editar"))
                .variant(ButtonVariant::Ghost)
                .on_click(|_, window, cx| {
                    if cx.has_global::<StreamUiState>() {
                        cx.global_mut::<StreamUiState>().pantalla.editar();
                        window.refresh();
                    }
                }),
        )
        .into_any_element()
}

/// La barra de la edición (al centro, donde no hay piezas de fábrica): ayuda, tamaño, de
/// fábrica, cancelar y guardar.
fn barra_edicion(p: &PantallaTactil, area: Area) -> AnyElement {
    let hay_elegida = p.edicion.as_ref().is_some_and(|e| e.elegida.is_some());
    let accion = |id: &'static str, texto: &'static str, f: fn(&mut StreamUiState)| {
        Button::new(id, texto).variant(ButtonVariant::Ghost).on_click(move |_, window, cx| {
            if cx.has_global::<StreamUiState>() {
                f(cx.global_mut::<StreamUiState>());
                window.refresh();
            }
        })
    };
    div()
        .absolute()
        .top(px(area.h * 0.36))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(theme::SP_2))
                .p(px(theme::SP_3))
                .rounded(px(theme::RADIUS_MD))
                .bg(theme::surface().opacity(0.92))
                .border_1()
                .border_color(theme::outline())
                .child(
                    div()
                        .max_w(px(560.0))
                        .text_size(px(theme::SIZE_BODY))
                        .text_color(theme::text_secondary())
                        .child(t!("tactil.editar_ayuda")),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_center()
                        .gap(px(theme::SP_2))
                        .child(
                            accion("tactil-menos", t!("tactil.mas_chico"), |s| {
                                if let Some(e) = s.pantalla.edicion.as_mut() {
                                    e.escalar(-0.1);
                                }
                            })
                            .disabled(!hay_elegida),
                        )
                        .child(
                            accion("tactil-mas", t!("tactil.mas_grande"), |s| {
                                if let Some(e) = s.pantalla.edicion.as_mut() {
                                    e.escalar(0.1);
                                }
                            })
                            .disabled(!hay_elegida),
                        )
                        .child(accion("tactil-fabrica", t!("tactil.de_fabrica"), |s| {
                            if let Some(e) = s.pantalla.edicion.as_mut() {
                                e.disposicion = Disposicion::de_fabrica();
                                e.elegida = None;
                            }
                        }))
                        .child(accion("tactil-cancelar", t!("tactil.cancelar"), |s| {
                            s.pantalla.edicion = None;
                        }))
                        .child(
                            accion("tactil-guardar", t!("tactil.guardar"), |s| {
                                let settings = s.backend.settings().clone();
                                let mut st = settings.lock().unwrap_or_else(|e| e.into_inner());
                                guardar_edicion(&mut s.pantalla, &mut st);
                            })
                            .variant(ButtonVariant::Primary),
                        ),
                ),
        )
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Pruebas (sin pantalla táctil: los toques se arman a mano)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Area = Area { x: 0.0, y: 0.0, w: 1920.0, h: 1080.0 };

    fn ev(id: u64, phase: TouchPhase, x: f32, y: f32) -> TouchEvent {
        TouchEvent { id: TouchId(id), phase, position: gpui::point(px(x), px(y)), time: None }
    }

    fn pantalla(modo: PantallaEnJuego, mando: MandoEnPantalla) -> PantallaTactil {
        PantallaTactil { modo, modo_mando: mando, ..Default::default() }
    }

    fn toques(s: &ControllerState) -> Vec<(u16, u16)> {
        s.touches.iter().filter(|t| t.id >= 0).map(|t| (t.x, t.y)).collect()
    }

    fn centro(p: &PantallaTactil, pieza: Pieza) -> (f32, f32) {
        p.disposicion.0.iter().find(|c| c.pieza == pieza).unwrap().caja(AREA).0
    }

    #[test]
    fn directo_pone_el_toque_donde_esta_el_dedo() {
        let mut p = pantalla(PantallaEnJuego::PanelDirecto, MandoEnPantalla::Nunca);
        let t0 = Instant::now();
        p.tocar(&ev(1, TouchPhase::Started, 960.0, 540.0), AREA, t0);
        let s = p.estado(t0).unwrap();
        assert_eq!(toques(&s), [(960, 540)]);
        assert_eq!(s.buttons & BUTTON_TOUCHPAD, 0);
        // Un segundo dedo, y se mueven; fuera de la imagen queda en el borde del panel.
        p.tocar(&ev(2, TouchPhase::Started, 0.0, 1080.0), AREA, t0);
        p.tocar(&ev(1, TouchPhase::Moved, 2500.0, -10.0), AREA, t0);
        assert_eq!(toques(&p.estado(t0).unwrap()), [(1920, 0), (0, 1079)]);
        // Un tercero no entra (el DualSense tiene dos).
        p.tocar(&ev(3, TouchPhase::Started, 100.0, 100.0), AREA, t0);
        assert_eq!(toques(&p.estado(t0).unwrap()).len(), 2);
        // Soltar después de moverse no es un clic.
        let t1 = t0 + Duration::from_millis(400);
        p.tocar(&ev(1, TouchPhase::Ended, 2500.0, -10.0), AREA, t1);
        p.tocar(&ev(2, TouchPhase::Ended, 0.0, 1080.0), AREA, t1);
        p.tocar(&ev(3, TouchPhase::Ended, 100.0, 100.0), AREA, t1);
        assert_eq!(p.estado(t1), None);
    }

    #[test]
    fn tocar_es_el_clic_y_doble_toque_sostenido_el_clic_largo() {
        let mut p = pantalla(PantallaEnJuego::PanelDirecto, MandoEnPantalla::Nunca);
        let t0 = Instant::now();
        p.tocar(&ev(1, TouchPhase::Started, 480.0, 270.0), AREA, t0);
        let t1 = t0 + Duration::from_millis(80);
        p.tocar(&ev(1, TouchPhase::Ended, 482.0, 271.0), AREA, t1);
        let s = p.estado(t1).unwrap();
        assert_ne!(s.buttons & BUTTON_TOUCHPAD, 0, "tocar aprieta el panel");
        assert_eq!(toques(&s), [(480, 270)], "con el dedo donde tocó");
        assert_eq!(p.estado(t1 + PULSO_CLIC), None, "y lo suelta solo");
        // Doble toque: el segundo dedo aprieta mientras siga apoyado.
        let t2 = t1 + Duration::from_millis(150);
        p.tocar(&ev(2, TouchPhase::Started, 480.0, 270.0), AREA, t2);
        let t3 = t2 + Duration::from_secs(2);
        assert_ne!(p.estado(t3).unwrap().buttons & BUTTON_TOUCHPAD, 0);
        p.tocar(&ev(2, TouchPhase::Moved, 900.0, 270.0), AREA, t3);
        assert_ne!(p.estado(t3).unwrap().buttons & BUTTON_TOUCHPAD, 0, "también arrastrando");
        p.tocar(&ev(2, TouchPhase::Ended, 900.0, 270.0), AREA, t3);
        assert_eq!(p.estado(t3), None);
    }

    #[test]
    fn trackpad_mueve_el_toque_desde_donde_quedo() {
        let mut p = pantalla(PantallaEnJuego::PanelTrackpad, MandoEnPantalla::Nunca);
        let t0 = Instant::now();
        // Empieza al centro del panel, toque donde toque.
        p.tocar(&ev(1, TouchPhase::Started, 100.0, 100.0), AREA, t0);
        assert_eq!(toques(&p.estado(t0).unwrap()), [(960, 540)]);
        p.tocar(&ev(1, TouchPhase::Moved, 300.0, 50.0), AREA, t0);
        assert_eq!(toques(&p.estado(t0).unwrap()), [(1160, 490)]);
        p.tocar(&ev(1, TouchPhase::Ended, 300.0, 50.0), AREA, t0 + Duration::from_secs(1));
        // El próximo dedo sigue desde ahí.
        let t1 = t0 + Duration::from_secs(2);
        p.tocar(&ev(2, TouchPhase::Started, 1500.0, 900.0), AREA, t1);
        assert_eq!(toques(&p.estado(t1).unwrap()), [(1160, 490)]);
    }

    #[test]
    fn con_xbox_o_en_nada_la_imagen_no_es_panel() {
        let t0 = Instant::now();
        for mut p in [
            PantallaTactil { xbox: true, ..pantalla(PantallaEnJuego::PanelDirecto, MandoEnPantalla::Nunca) },
            pantalla(PantallaEnJuego::Nada, MandoEnPantalla::Nunca),
        ] {
            p.tocar(&ev(1, TouchPhase::Started, 960.0, 540.0), AREA, t0);
            p.tocar(&ev(1, TouchPhase::Ended, 960.0, 540.0), AREA, t0);
            assert_eq!(p.estado(t0), None);
        }
    }

    #[test]
    fn el_mando_en_pantalla_aprieta_lo_que_se_toca() {
        let mut p = pantalla(PantallaEnJuego::PanelDirecto, MandoEnPantalla::Siempre);
        let t0 = Instant::now();
        let ((bx, by), bw, _) = p.disposicion.0[3].caja(AREA);
        assert_eq!(p.disposicion.0[3].pieza, Pieza::Botones);
        // ✕ (abajo en los botones), R2 y la palanca izquierda a fondo hacia arriba, a la vez.
        p.tocar(&ev(1, TouchPhase::Started, bx, by + bw * 0.35), AREA, t0);
        let r2 = centro(&p, Pieza::R2);
        p.tocar(&ev(2, TouchPhase::Started, r2.0, r2.1), AREA, t0);
        let (lx, ly) = centro(&p, Pieza::PalancaIzq);
        p.tocar(&ev(3, TouchPhase::Started, lx, ly), AREA, t0);
        p.tocar(&ev(3, TouchPhase::Moved, lx, ly - 1000.0), AREA, t0);
        let s = p.estado(t0).unwrap();
        assert_eq!(s.buttons, BUTTON_CROSS);
        assert_eq!(s.r2_state, 255);
        assert_eq!((s.left_x, s.left_y), (0, -32767));
        assert!(toques(&s).is_empty(), "lo del mando no toca el panel");
        // Cruceta en diagonal (arriba y a la derecha).
        let (cx, cy) = centro(&p, Pieza::Cruz);
        p.tocar(&ev(4, TouchPhase::Started, cx + 40.0, cy - 40.0), AREA, t0);
        assert_eq!(
            p.estado(t0).unwrap().buttons,
            BUTTON_CROSS | BUTTON_DPAD_UP | BUTTON_DPAD_RIGHT
        );
        for id in 1..=4 {
            p.tocar(&ev(id, TouchPhase::Ended, 0.0, 0.0), AREA, t0);
        }
        assert_eq!(p.estado(t0), None);
        // Fuera de las piezas sigue siendo el panel.
        p.tocar(&ev(5, TouchPhase::Started, 960.0, 540.0), AREA, t0);
        assert_eq!(toques(&p.estado(t0).unwrap()), [(960, 540)]);
    }

    #[test]
    fn doble_toque_en_una_palanca_es_l3() {
        let mut p = pantalla(PantallaEnJuego::Nada, MandoEnPantalla::Siempre);
        let (rx, ry) = centro(&p, Pieza::PalancaDer);
        let t0 = Instant::now();
        p.tocar(&ev(1, TouchPhase::Started, rx, ry), AREA, t0);
        assert_eq!(p.estado(t0), None, "en el centro, la palanca no se mueve");
        let t1 = t0 + Duration::from_millis(100);
        p.tocar(&ev(1, TouchPhase::Ended, rx, ry), AREA, t1);
        let t2 = t1 + Duration::from_millis(100);
        p.tocar(&ev(2, TouchPhase::Started, rx, ry), AREA, t2);
        assert_eq!(p.estado(t2).unwrap().buttons, BUTTON_R3);
        p.tocar(&ev(2, TouchPhase::Ended, rx, ry), AREA, t2);
        // Después de un rato ya no cuenta como doble toque.
        let t3 = t2 + Duration::from_secs(1);
        p.tocar(&ev(3, TouchPhase::Started, rx, ry), AREA, t3);
        assert_eq!(p.estado(t3), None);
    }

    #[test]
    fn automatico_aparece_al_tocar_sin_mando_conectado() {
        let mut p = pantalla(PantallaEnJuego::PanelDirecto, MandoEnPantalla::Automatico);
        assert!(!p.mando_visible());
        p.tocada = true;
        assert!(p.mando_visible());
        p.hay_mando_fisico = true;
        assert!(!p.mando_visible());
        let t0 = Instant::now();
        assert!(p.toca_mirar_mandos(t0));
        assert!(!p.toca_mirar_mandos(t0 + Duration::from_millis(500)));
        assert!(p.toca_mirar_mandos(t0 + CADA_CUANTO_MANDOS));
    }

    #[test]
    fn la_disposicion_se_guarda_y_se_lee() {
        let mut d = Disposicion::de_fabrica();
        d.0[0].x = 0.123;
        d.0[0].escala = 1.5;
        let texto = d.escribir();
        assert_eq!(Disposicion::leer(&texto), d);
        // Lo roto se ignora; lo que falta queda de fábrica; los valores se acotan.
        let leida = Disposicion::leer("cruz:0.5:0.5:9;nada:1:1:1;l1:x:0:1;r1:2:-1:0.1");
        assert_eq!(leida.0[0].escala, ESCALA_MAX);
        let l1 = leida.0.iter().find(|c| c.pieza == Pieza::L1).unwrap();
        assert_eq!((l1.x, l1.y), Pieza::L1.de_fabrica());
        let r1 = leida.0.iter().find(|c| c.pieza == Pieza::R1).unwrap();
        assert_eq!((r1.x, r1.y, r1.escala), (1.0, 0.0, ESCALA_MIN));
        assert_eq!(Disposicion::leer(""), Disposicion::de_fabrica());
    }

    #[test]
    fn las_piezas_de_fabrica_no_se_pisan() {
        for area in [AREA, Area { x: 0.0, y: 0.0, w: 1280.0, h: 800.0 }, Area { x: 0.0, y: 0.0, w: 2400.0, h: 1080.0 }] {
            let d = Disposicion::de_fabrica();
            for (i, a) in d.0.iter().enumerate() {
                let ((ax, ay), aw, ah) = a.caja(area);
                assert!(ax - aw / 2.0 >= 0.0 && ax + aw / 2.0 <= area.w, "{:?} se sale", a.pieza);
                assert!(ay - ah / 2.0 >= 0.0 && ay + ah / 2.0 <= area.h, "{:?} se sale", a.pieza);
                for b in &d.0[i + 1..] {
                    let ((bx, by), bw, bh) = b.caja(area);
                    let separadas = (ax - bx).abs() >= (aw + bw) / 2.0 || (ay - by).abs() >= (ah + bh) / 2.0;
                    assert!(separadas, "{:?} pisa {:?} en {area:?}", a.pieza, b.pieza);
                }
            }
        }
    }

    #[test]
    fn editar_mueve_y_agranda_sin_mandar_nada() {
        let mut p = pantalla(PantallaEnJuego::PanelDirecto, MandoEnPantalla::Siempre);
        p.editar();
        let (lx, ly) = centro(&p, Pieza::L1);
        let t0 = Instant::now();
        p.tocar(&ev(1, TouchPhase::Started, lx, ly), AREA, t0);
        p.tocar(&ev(1, TouchPhase::Moved, lx + 192.0, ly + 108.0), AREA, t0);
        p.tocar(&ev(1, TouchPhase::Ended, lx + 192.0, ly + 108.0), AREA, t0);
        assert_eq!(p.estado(t0), None, "editando, la consola no recibe nada");
        let e = p.edicion.as_mut().unwrap();
        let i = e.elegida.unwrap();
        assert_eq!(e.disposicion.0[i].pieza, Pieza::L1);
        let (x0, y0) = Pieza::L1.de_fabrica();
        assert!((e.disposicion.0[i].x - (x0 + 0.1)).abs() < 1e-4);
        assert!((e.disposicion.0[i].y - (y0 + 0.1)).abs() < 1e-4);
        for _ in 0..30 {
            e.escalar(0.1);
        }
        assert_eq!(e.disposicion.0[i].escala, ESCALA_MAX);
        // Sin guardar, la disposición de antes sigue igual.
        assert_eq!(p.disposicion, Disposicion::de_fabrica());
        p.edicion = None;
        assert!(p.estado(t0).is_none());
    }
}
