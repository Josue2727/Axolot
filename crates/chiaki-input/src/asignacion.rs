// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Extra: asignación de controles (Ajustes › Control › «Configurar controles…»).
//!
//! Aquí está solo la lógica, sin interfaz, para poder probarla:
//!
//! - [`DESTINOS`]: los 26 controles de la PS que se asignan (los mismos que `keymap/*`, con el
//!   código `ext` de [`crate::keyboard`]).
//! - [`Asignacion`]: qué entrada da cada destino, con conflictos e intercambio. El teclado usa
//!   [`MapaTeclado`] (una [`Key`] por destino, guardado en `keymap/*` como siempre).
//! - [`MapaMando`]: lo mismo para un mando, más la zona muerta y el recorrido de las palancas.
//!   [`MapaMando::aplicar`] convierte lo que lee el mando en lo que recibe la consola.
//! - [`Captura`]: «presiona un botón…»: detecta qué se apretó o movió desde que empezó la espera,
//!   sin confundirse con una palanca que ya estaba torcida o un gatillo que ya estaba abajo.
//! - [`validar_nombre`]: nombres de los perfiles de entrada.
//!
//! Los mandos llegan ya con la distribución de la PS (SDL3 y el HID de Sony los traducen: abajo
//! = ✕, la Y de las palancas positiva hacia abajo), así que una [`Fuente`] se escribe con los
//! mismos nombres que los destinos: `b.cross` es «el botón de abajo del mando».

use std::collections::HashMap;
use std::fmt;

use chiaki_core::controller::{
    ControllerState, ANALOG_BUTTON_L2, ANALOG_BUTTON_R2, BUTTON_BOX, BUTTON_CROSS,
    BUTTON_DPAD_DOWN, BUTTON_DPAD_LEFT, BUTTON_DPAD_RIGHT, BUTTON_DPAD_UP, BUTTON_L1, BUTTON_L3,
    BUTTON_MOON, BUTTON_OPTIONS, BUTTON_PS, BUTTON_PYRAMID, BUTTON_R1, BUTTON_R3, BUTTON_SHARE,
    BUTTON_TOUCHPAD,
};

use crate::keyboard::{button_settings_name, ext, ButtonOrAxis, Key, KeyboardMapper};

/// Los controles de la PS que se asignan, en el orden de la lista (por grupos).
pub const DESTINOS: [u32; 26] = [
    // Botones
    BUTTON_CROSS,
    BUTTON_MOON,
    BUTTON_BOX,
    BUTTON_PYRAMID,
    // Cruceta
    BUTTON_DPAD_UP,
    BUTTON_DPAD_DOWN,
    BUTTON_DPAD_LEFT,
    BUTTON_DPAD_RIGHT,
    // Palancas
    ext::ANALOG_STICK_LEFT_Y_UP,
    ext::ANALOG_STICK_LEFT_Y_DOWN,
    ext::ANALOG_STICK_LEFT_X_DOWN,
    ext::ANALOG_STICK_LEFT_X_UP,
    BUTTON_L3,
    ext::ANALOG_STICK_RIGHT_Y_UP,
    ext::ANALOG_STICK_RIGHT_Y_DOWN,
    ext::ANALOG_STICK_RIGHT_X_DOWN,
    ext::ANALOG_STICK_RIGHT_X_UP,
    BUTTON_R3,
    // Gatillos
    BUTTON_L1,
    BUTTON_R1,
    ANALOG_BUTTON_L2,
    ANALOG_BUTTON_R2,
    // Sistema
    BUTTON_OPTIONS,
    BUTTON_SHARE,
    BUTTON_TOUCHPAD,
    BUTTON_PS,
];

/// Grupo de un destino en la lista.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Grupo {
    Botones,
    Cruceta,
    Palancas,
    Gatillos,
    Sistema,
}

impl Grupo {
    pub const TODOS: [Grupo; 5] = [
        Grupo::Botones,
        Grupo::Cruceta,
        Grupo::Palancas,
        Grupo::Gatillos,
        Grupo::Sistema,
    ];
}

/// El grupo de `destino` (`None` si no es uno de [`DESTINOS`]).
pub fn grupo(destino: u32) -> Option<Grupo> {
    Some(match destino {
        BUTTON_CROSS | BUTTON_MOON | BUTTON_BOX | BUTTON_PYRAMID => Grupo::Botones,
        BUTTON_DPAD_UP | BUTTON_DPAD_DOWN | BUTTON_DPAD_LEFT | BUTTON_DPAD_RIGHT => Grupo::Cruceta,
        BUTTON_L1 | BUTTON_R1 | ANALOG_BUTTON_L2 | ANALOG_BUTTON_R2 => Grupo::Gatillos,
        BUTTON_OPTIONS | BUTTON_SHARE | BUTTON_TOUCHPAD | BUTTON_PS => Grupo::Sistema,
        BUTTON_L3 | BUTTON_R3 => Grupo::Palancas,
        d if direccion(d).is_some() => Grupo::Palancas,
        _ => return None,
    })
}

/// Nombre del destino en el INI (`keymap/<nombre>`, perfiles).
pub fn nombre_ini(destino: u32) -> Option<&'static str> {
    button_settings_name(destino)
}

/// Destino a partir de su nombre en el INI.
pub fn destino_de_nombre(nombre: &str) -> Option<u32> {
    DESTINOS
        .iter()
        .copied()
        .find(|d| button_settings_name(*d) == Some(nombre))
}

/// Gatillo analógico.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Gatillo {
    L2,
    R2,
}

/// Eje de una palanca (convenio de la PS: X positiva a la derecha, Y positiva hacia abajo).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Eje {
    IzqX,
    IzqY,
    DerX,
    DerY,
}

impl Eje {
    pub const TODOS: [Eje; 4] = [Eje::IzqX, Eje::IzqY, Eje::DerX, Eje::DerY];

    fn valor(self, s: &ControllerState) -> i16 {
        match self {
            Eje::IzqX => s.left_x,
            Eje::IzqY => s.left_y,
            Eje::DerX => s.right_x,
            Eje::DerY => s.right_y,
        }
    }

    fn token(self) -> &'static str {
        match self {
            Eje::IzqX => "lx",
            Eje::IzqY => "ly",
            Eje::DerX => "rx",
            Eje::DerY => "ry",
        }
    }

    /// La palanca del eje.
    pub fn palanca(self) -> Palanca {
        match self {
            Eje::IzqX | Eje::IzqY => Palanca::Izq,
            Eje::DerX | Eje::DerY => Palanca::Der,
        }
    }
}

/// Hacia qué lado del eje.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Sentido {
    /// Derecha (X) o abajo (Y).
    Pos,
    /// Izquierda (X) o arriba (Y).
    Neg,
}

/// Palanca izquierda o derecha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Palanca {
    Izq,
    Der,
}

impl Palanca {
    /// Índice en `zona_muerta`/`rango`.
    pub fn indice(self) -> usize {
        match self {
            Palanca::Izq => 0,
            Palanca::Der => 1,
        }
    }

    /// Los destinos de sus cuatro direcciones: arriba, abajo, izquierda, derecha.
    pub fn direcciones(self) -> [u32; 4] {
        match self {
            Palanca::Izq => [
                ext::ANALOG_STICK_LEFT_Y_UP,
                ext::ANALOG_STICK_LEFT_Y_DOWN,
                ext::ANALOG_STICK_LEFT_X_DOWN,
                ext::ANALOG_STICK_LEFT_X_UP,
            ],
            Palanca::Der => [
                ext::ANALOG_STICK_RIGHT_Y_UP,
                ext::ANALOG_STICK_RIGHT_Y_DOWN,
                ext::ANALOG_STICK_RIGHT_X_DOWN,
                ext::ANALOG_STICK_RIGHT_X_UP,
            ],
        }
    }

    fn ejes(self) -> (Eje, Eje) {
        match self {
            Palanca::Izq => (Eje::IzqX, Eje::IzqY),
            Palanca::Der => (Eje::DerX, Eje::DerY),
        }
    }

    /// Posición (x, y) de la palanca en `s`.
    pub fn posicion(self, s: &ControllerState) -> (i16, i16) {
        let (x, y) = self.ejes();
        (x.valor(s), y.valor(s))
    }
}

/// Dirección de palanca de un destino (`ext::ANALOG_STICK_*`).
pub fn direccion(destino: u32) -> Option<(Eje, Sentido)> {
    Some(match destino {
        ext::ANALOG_STICK_LEFT_X_UP => (Eje::IzqX, Sentido::Pos),
        ext::ANALOG_STICK_LEFT_X_DOWN => (Eje::IzqX, Sentido::Neg),
        // «Arriba» en el INI es la Y negativa de la PS (como `apply_keyboard_state`).
        ext::ANALOG_STICK_LEFT_Y_UP => (Eje::IzqY, Sentido::Neg),
        ext::ANALOG_STICK_LEFT_Y_DOWN => (Eje::IzqY, Sentido::Pos),
        ext::ANALOG_STICK_RIGHT_X_UP => (Eje::DerX, Sentido::Pos),
        ext::ANALOG_STICK_RIGHT_X_DOWN => (Eje::DerX, Sentido::Neg),
        ext::ANALOG_STICK_RIGHT_Y_UP => (Eje::DerY, Sentido::Neg),
        ext::ANALOG_STICK_RIGHT_Y_DOWN => (Eje::DerY, Sentido::Pos),
        _ => return None,
    })
}

/// El destino de una dirección de palanca (inversa de [`direccion`]).
fn destino_de_direccion(eje: Eje, sentido: Sentido) -> u32 {
    match (eje, sentido) {
        (Eje::IzqX, Sentido::Pos) => ext::ANALOG_STICK_LEFT_X_UP,
        (Eje::IzqX, Sentido::Neg) => ext::ANALOG_STICK_LEFT_X_DOWN,
        (Eje::IzqY, Sentido::Neg) => ext::ANALOG_STICK_LEFT_Y_UP,
        (Eje::IzqY, Sentido::Pos) => ext::ANALOG_STICK_LEFT_Y_DOWN,
        (Eje::DerX, Sentido::Pos) => ext::ANALOG_STICK_RIGHT_X_UP,
        (Eje::DerX, Sentido::Neg) => ext::ANALOG_STICK_RIGHT_X_DOWN,
        (Eje::DerY, Sentido::Neg) => ext::ANALOG_STICK_RIGHT_Y_UP,
        (Eje::DerY, Sentido::Pos) => ext::ANALOG_STICK_RIGHT_Y_DOWN,
    }
}

/// ¿Es uno de los 16 botones digitales?
fn es_boton(destino: u32) -> bool {
    destino != 0 && destino <= BUTTON_PS && destino.is_power_of_two()
}

/// Una entrada física del mando (ya con la distribución de la PS, ver la doc del módulo).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Fuente {
    /// Uno de los 16 botones (bit de `ControllerState::buttons`).
    Boton(u32),
    Gatillo(Gatillo),
    Eje(Eje, Sentido),
}

/// A partir de esta fracción un gatillo o una palanca cuentan como botón apretado.
pub const UMBRAL_DIGITAL: f32 = 0.5;

impl Fuente {
    /// La entrada que da `destino` sin asignación propia (el mismo control).
    pub fn por_defecto(destino: u32) -> Option<Fuente> {
        if es_boton(destino) {
            return Some(Fuente::Boton(destino));
        }
        match destino {
            ANALOG_BUTTON_L2 => Some(Fuente::Gatillo(Gatillo::L2)),
            ANALOG_BUTTON_R2 => Some(Fuente::Gatillo(Gatillo::R2)),
            d => direccion(d).map(|(e, s)| Fuente::Eje(e, s)),
        }
    }

    /// El destino del que esta fuente es la predeterminada (para mostrarla con su nombre).
    pub fn destino_natural(self) -> u32 {
        match self {
            Fuente::Boton(b) => b,
            Fuente::Gatillo(Gatillo::L2) => ANALOG_BUTTON_L2,
            Fuente::Gatillo(Gatillo::R2) => ANALOG_BUTTON_R2,
            Fuente::Eje(e, s) => destino_de_direccion(e, s),
        }
    }

    /// Cuánto está activa, de 0 a 1.
    pub fn valor(self, s: &ControllerState) -> f32 {
        match self {
            Fuente::Boton(b) => {
                if s.buttons & b != 0 {
                    1.0
                } else {
                    0.0
                }
            }
            Fuente::Gatillo(Gatillo::L2) => f32::from(s.l2_state) / 255.0,
            Fuente::Gatillo(Gatillo::R2) => f32::from(s.r2_state) / 255.0,
            Fuente::Eje(e, sentido) => {
                let v = f32::from(e.valor(s)) / 32767.0;
                let v = match sentido {
                    Sentido::Pos => v,
                    Sentido::Neg => -v,
                };
                v.clamp(0.0, 1.0)
            }
        }
    }

    /// Texto para el INI: `b.cross`, `t.l2`, `a.lx+`, `a.ry-`.
    pub fn token(self) -> String {
        match self {
            Fuente::Boton(b) => format!("b.{}", button_settings_name(b).unwrap_or("?")),
            Fuente::Gatillo(Gatillo::L2) => "t.l2".to_owned(),
            Fuente::Gatillo(Gatillo::R2) => "t.r2".to_owned(),
            Fuente::Eje(e, s) => format!(
                "a.{}{}",
                e.token(),
                match s {
                    Sentido::Pos => '+',
                    Sentido::Neg => '-',
                }
            ),
        }
    }

    /// Inversa de [`Fuente::token`].
    pub fn desde_token(t: &str) -> Option<Fuente> {
        let (tipo, resto) = t.trim().split_once('.')?;
        match tipo {
            "b" => DESTINOS
                .iter()
                .copied()
                .filter(|d| es_boton(*d))
                .find(|d| button_settings_name(*d) == Some(resto))
                .map(Fuente::Boton),
            "t" => match resto {
                "l2" => Some(Fuente::Gatillo(Gatillo::L2)),
                "r2" => Some(Fuente::Gatillo(Gatillo::R2)),
                _ => None,
            },
            "a" => {
                let (eje, signo) = resto.split_at(resto.len().checked_sub(1)?);
                let eje = Eje::TODOS.into_iter().find(|e| e.token() == eje)?;
                let sentido = match signo {
                    "+" => Sentido::Pos,
                    "-" => Sentido::Neg,
                    _ => return None,
                };
                Some(Fuente::Eje(eje, sentido))
            }
            _ => None,
        }
    }
}

/// Qué hacer cuando la entrada ya la usaba otro destino.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resolver {
    /// El otro destino se queda con la entrada que tenía este.
    Intercambiar,
    /// El otro destino se queda sin entrada.
    Mover,
}

/// Qué entrada (tecla o [`Fuente`]) da cada destino. Una entrada da un solo destino: al
/// asignarla a otro se resuelve el conflicto con [`Resolver`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asignacion<E> {
    /// En el orden de [`DESTINOS`], siempre los 26.
    entradas: Vec<(u32, Option<E>)>,
}

impl<E: Copy + Eq> Asignacion<E> {
    /// Con la entrada de cada destino según `f`.
    pub fn con(f: impl Fn(u32) -> Option<E>) -> Self {
        Self {
            entradas: DESTINOS.iter().map(|d| (*d, f(*d))).collect(),
        }
    }

    /// La entrada de `destino`.
    pub fn entrada(&self, destino: u32) -> Option<E> {
        self.entradas
            .iter()
            .find(|(d, _)| *d == destino)
            .and_then(|(_, e)| *e)
    }

    /// Todas, en el orden de [`DESTINOS`].
    pub fn entradas(&self) -> impl Iterator<Item = (u32, Option<E>)> + '_ {
        self.entradas.iter().copied()
    }

    /// Los otros destinos que ya usan `entrada`.
    pub fn conflictos(&self, destino: u32, entrada: E) -> Vec<u32> {
        self.entradas
            .iter()
            .filter(|(d, e)| *d != destino && *e == Some(entrada))
            .map(|(d, _)| *d)
            .collect()
    }

    /// Asigna `entrada` a `destino` (o lo deja sin entrada con `None`). Si otro destino la
    /// usaba, se resuelve con `resolver`. Devuelve los destinos que cambiaron además de este.
    pub fn asignar(&mut self, destino: u32, entrada: Option<E>, resolver: Resolver) -> Vec<u32> {
        let anterior = self.entrada(destino);
        let mut tocados = Vec::new();
        if let Some(e) = entrada {
            for otro in self.conflictos(destino, e) {
                let nueva = match resolver {
                    Resolver::Intercambiar => anterior,
                    Resolver::Mover => None,
                };
                self.poner(otro, nueva);
                tocados.push(otro);
            }
        }
        self.poner(destino, entrada);
        tocados
    }

    fn poner(&mut self, destino: u32, entrada: Option<E>) {
        if let Some(slot) = self.entradas.iter_mut().find(|(d, _)| *d == destino) {
            slot.1 = entrada;
        }
    }
}

// ---------------------------------------------------------------------------
// Teclado
// ---------------------------------------------------------------------------

/// La asignación del teclado. Se guarda en `keymap/*` como siempre (nombres de tecla de Qt);
/// un valor vacío es «sin tecla».
pub type MapaTeclado = Asignacion<Key>;

impl Asignacion<Key> {
    /// Desde `Settings::controller_mapping()` (botón en código `ext`, nombre de la tecla). Un
    /// nombre vacío o que no se entiende queda sin tecla aquí, pero no se toca en el INI hasta
    /// que se asigne ese destino.
    pub fn desde_keymap(keymap: &[(u32, String)]) -> Self {
        Self::con(|d| {
            keymap
                .iter()
                .find(|(b, _)| *b == d)
                .and_then(|(_, k)| Key::from_qt_name(k))
        })
    }

    /// Las teclas de fábrica (`Settings::GetControllerMapping` del cliente original).
    pub fn de_fabrica() -> Self {
        let m = KeyboardMapper::cpp_defaults();
        Self::con(|d| {
            m.key_map
                .iter()
                .find(|(_, t)| t.to_ext() == d)
                .map(|(k, _)| *k)
        })
    }

    /// El valor para `keymap/<destino>` (vacío = sin tecla).
    pub fn valor_ini(&self, destino: u32) -> String {
        self.entrada(destino)
            .map(Key::to_qt_name)
            .unwrap_or_default()
    }

    /// Para el stream y el visor.
    pub fn mapper(&self) -> KeyboardMapper {
        let mut m = KeyboardMapper::cpp_defaults();
        m.clear();
        for (d, k) in self.entradas() {
            if let (Some(k), Some(t)) = (k, ButtonOrAxis::from_ext(d)) {
                m.set_mapping(k, t);
            }
        }
        m
    }
}

// ---------------------------------------------------------------------------
// Mando
// ---------------------------------------------------------------------------

/// Zona muerta máxima (%), como `settings/stick_deadzone`.
pub const ZONA_MAX: u8 = 100;
/// Recorrido de las palancas (%): cuánto hay que empujar para dar el máximo.
pub const RANGO_MIN: u8 = 50;
pub const RANGO_MAX: u8 = 150;
pub const RANGO_DEFECTO: u8 = 100;

/// La asignación de un mando y el ajuste de sus palancas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapaMando {
    pub fuentes: Asignacion<Fuente>,
    /// Zona muerta de cada palanca (%). `None` = la general de Ajustes (`settings/stick_deadzone`).
    pub zona_muerta: [Option<u8>; 2],
    /// Recorrido de cada palanca (%): con 100 llega al máximo empujando a fondo, con 80 antes y
    /// con 120 no llega del todo.
    pub rango: [u8; 2],
}

impl Default for MapaMando {
    fn default() -> Self {
        Self {
            fuentes: Asignacion::con(Fuente::por_defecto),
            zona_muerta: [None, None],
            rango: [RANGO_DEFECTO; 2],
        }
    }
}

const CLAVE_ZONA: [&str; 2] = ["zona_izq", "zona_der"];
const CLAVE_RANGO: [&str; 2] = ["rango_izq", "rango_der"];

impl MapaMando {
    /// ¿Igual que sin asignación propia?
    pub fn es_por_defecto(&self) -> bool {
        *self == MapaMando::default()
    }

    /// Zona muerta en uso de una palanca (con la general si no tiene propia).
    pub fn zona(&self, p: Palanca, general: u8) -> u8 {
        self.zona_muerta[p.indice()]
            .unwrap_or(general)
            .min(ZONA_MAX)
    }

    /// Para el INI: (destino o ajuste, valor). Sin entrada = valor vacío.
    pub fn a_pares(&self) -> Vec<(String, String)> {
        let mut v: Vec<(String, String)> = self
            .fuentes
            .entradas()
            .filter_map(|(d, f)| {
                Some((
                    nombre_ini(d)?.to_owned(),
                    f.map(Fuente::token).unwrap_or_default(),
                ))
            })
            .collect();
        for i in 0..2 {
            if let Some(z) = self.zona_muerta[i] {
                v.push((CLAVE_ZONA[i].to_owned(), z.min(ZONA_MAX).to_string()));
            }
            v.push((CLAVE_RANGO[i].to_owned(), self.rango[i].to_string()));
        }
        v
    }

    /// Inversa de [`MapaMando::a_pares`]. Lo que falta o no se entiende queda como de fábrica.
    pub fn desde_pares<K: AsRef<str>, V: AsRef<str>>(pares: &[(K, V)]) -> Self {
        let mut m = MapaMando::default();
        for (k, v) in pares {
            let (k, v) = (k.as_ref(), v.as_ref().trim());
            if let Some(d) = destino_de_nombre(k) {
                if v.is_empty() {
                    m.fuentes.poner(d, None);
                } else if let Some(f) = Fuente::desde_token(v) {
                    m.fuentes.poner(d, Some(f));
                }
            } else if let Some(i) = CLAVE_ZONA.iter().position(|c| *c == k) {
                if let Ok(z) = v.parse::<u8>() {
                    m.zona_muerta[i] = Some(z.min(ZONA_MAX));
                }
            } else if let Some(i) = CLAVE_RANGO.iter().position(|c| *c == k) {
                if let Ok(r) = v.parse::<u8>() {
                    m.rango[i] = r.clamp(RANGO_MIN, RANGO_MAX);
                }
            }
        }
        m
    }

    /// Lo que recibe la consola a partir de lo que lee el mando: zona muerta y recorrido en cada
    /// palanca y luego la asignación. Toques, giroscopio y lo demás pasan tal cual.
    pub fn aplicar(&self, crudo: &ControllerState, zona_general: u8) -> ControllerState {
        let mut s = *crudo;
        for p in [Palanca::Izq, Palanca::Der] {
            let (x, y) = p.posicion(&s);
            let (nx, ny) =
                procesar_palanca(x, y, self.zona(p, zona_general), self.rango[p.indice()]);
            match p {
                Palanca::Izq => (s.left_x, s.left_y) = (nx, ny),
                Palanca::Der => (s.right_x, s.right_y) = (nx, ny),
            }
        }
        let identidad = self.fuentes == Asignacion::con(Fuente::por_defecto);
        if identidad {
            return s;
        }
        let entrada = s;
        s.buttons &= !0xFFFF;
        s.l2_state = 0;
        s.r2_state = 0;
        // Por eje: lo que empuja hacia el lado positivo y hacia el negativo.
        let mut ejes = [(0f32, 0f32); 4];
        for (d, f) in self.fuentes.entradas() {
            let Some(f) = f else { continue };
            let v = f.valor(&entrada);
            if es_boton(d) {
                if v >= UMBRAL_DIGITAL {
                    s.buttons |= d;
                }
            } else if d == ANALOG_BUTTON_L2 {
                s.l2_state = s.l2_state.max((v * 255.0).round() as u8);
            } else if d == ANALOG_BUTTON_R2 {
                s.r2_state = s.r2_state.max((v * 255.0).round() as u8);
            } else if let Some((e, sentido)) = direccion(d) {
                let i = Eje::TODOS.iter().position(|x| *x == e).unwrap_or(0);
                match sentido {
                    Sentido::Pos => ejes[i].0 = ejes[i].0.max(v),
                    Sentido::Neg => ejes[i].1 = ejes[i].1.max(v),
                }
            }
        }
        let eje = |i: usize| -> i16 {
            let (pos, neg) = ejes[i];
            ((pos - neg).clamp(-1.0, 1.0) * 32767.0).round() as i16
        };
        // Sin asignación cambiada en un eje, el valor exacto (incluido el -32768 de SDL).
        let exacto = |i: usize, d_pos: u32, d_neg: u32, e: Eje, v: i16| -> i16 {
            if self.fuentes.entrada(d_pos) == Some(Fuente::Eje(e, Sentido::Pos))
                && self.fuentes.entrada(d_neg) == Some(Fuente::Eje(e, Sentido::Neg))
            {
                v
            } else {
                eje(i)
            }
        };
        s.left_x = exacto(
            0,
            ext::ANALOG_STICK_LEFT_X_UP,
            ext::ANALOG_STICK_LEFT_X_DOWN,
            Eje::IzqX,
            entrada.left_x,
        );
        s.left_y = exacto(
            1,
            ext::ANALOG_STICK_LEFT_Y_DOWN,
            ext::ANALOG_STICK_LEFT_Y_UP,
            Eje::IzqY,
            entrada.left_y,
        );
        s.right_x = exacto(
            2,
            ext::ANALOG_STICK_RIGHT_X_UP,
            ext::ANALOG_STICK_RIGHT_X_DOWN,
            Eje::DerX,
            entrada.right_x,
        );
        s.right_y = exacto(
            3,
            ext::ANALOG_STICK_RIGHT_Y_DOWN,
            ext::ANALOG_STICK_RIGHT_Y_UP,
            Eje::DerY,
            entrada.right_y,
        );
        s
    }

    /// Asigna una palanca entera: sus cuatro direcciones a las de `fuente` (con el mismo
    /// sentido). Si las de `fuente` las usaba la otra palanca, se intercambian.
    pub fn asignar_palanca(&mut self, destino: Palanca, fuente: Palanca) {
        let (fx, fy) = fuente.ejes();
        let [arriba, abajo, izquierda, derecha] = destino.direcciones();
        for (d, f) in [
            (arriba, Fuente::Eje(fy, Sentido::Neg)),
            (abajo, Fuente::Eje(fy, Sentido::Pos)),
            (izquierda, Fuente::Eje(fx, Sentido::Neg)),
            (derecha, Fuente::Eje(fx, Sentido::Pos)),
        ] {
            self.fuentes.asignar(d, Some(f), Resolver::Intercambiar);
        }
    }

    /// Invierte el eje vertical de una palanca (arriba ↔ abajo).
    pub fn invertir_vertical(&mut self, p: Palanca) {
        let [arriba, abajo, ..] = p.direcciones();
        let (a, b) = (self.fuentes.entrada(arriba), self.fuentes.entrada(abajo));
        self.fuentes.poner(arriba, b);
        self.fuentes.poner(abajo, a);
    }
}

/// Zona muerta radial y recorrido de una palanca. Con zona 0 y recorrido 100 no cambia nada.
pub fn procesar_palanca(x: i16, y: i16, zona: u8, rango: u8) -> (i16, i16) {
    let rango = rango.clamp(RANGO_MIN, RANGO_MAX);
    if zona == 0 && rango == RANGO_DEFECTO {
        return (x, y);
    }
    let (fx, fy) = (f32::from(x) / 32767.0, f32::from(y) / 32767.0);
    let r = fx.hypot(fy);
    let dz = f32::from(zona.min(ZONA_MAX)) / 100.0;
    // Extra: con 100 % la palanca no hace nada (y no se divide entre cero).
    if r <= dz || r == 0.0 || dz >= 1.0 {
        return (0, 0);
    }
    let m = ((r - dz) / (1.0 - dz) * 100.0 / f32::from(rango)).min(1.0);
    let k = m / r;
    let a_i16 = |v: f32| ((v * k).clamp(-1.0, 1.0) * 32767.0).round() as i16;
    (a_i16(fx), a_i16(fy))
}

/// Clave de un mando en los ajustes: `045e-028e` (o `generico` sin VID/PID). Los mandos del
/// mismo modelo comparten asignación.
pub fn clave_dispositivo(vendor: Option<u16>, product: Option<u16>) -> String {
    match (vendor, product) {
        (Some(v), Some(p)) if v != 0 || p != 0 => format!("{v:04x}-{p:04x}"),
        _ => "generico".to_owned(),
    }
}

/// Las asignaciones de todos los mandos que tienen una propia, por [`clave_dispositivo`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MapasMando {
    pub por_clave: HashMap<String, MapaMando>,
}

impl MapasMando {
    /// Lo que recibe la consola de un mando (con su asignación o la de fábrica).
    pub fn aplicar(
        &self,
        info: &crate::GamepadDeviceInfo,
        crudo: &ControllerState,
        zona_general: u8,
    ) -> ControllerState {
        let clave = clave_dispositivo(info.vendor_id, info.product_id);
        match self.por_clave.get(&clave) {
            Some(m) => m.aplicar(crudo, zona_general),
            None => MapaMando::default().aplicar(crudo, zona_general),
        }
    }
}

// ---------------------------------------------------------------------------
// Captura («presiona un botón…»)
// ---------------------------------------------------------------------------

/// A partir de esta fracción se toma una palanca o un gatillo al capturar.
pub const UMBRAL_CAPTURA: f32 = 0.6;
/// Y tiene que haberse movido al menos esto desde donde estaba al empezar.
const MOVIMIENTO_CAPTURA: f32 = 0.45;

/// Lo que se espera al capturar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Espera {
    /// Cualquier botón, gatillo o dirección de palanca.
    Entrada,
    /// Una palanca entera (se mueve hacia cualquier lado).
    Palanca,
}

/// Lo que se capturó.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capturado {
    Fuente(Fuente),
    Palanca(Palanca),
}

/// Espera de una entrada del mando. Se compara con cómo estaba el mando al empezar: un botón
/// que ya estaba apretado cuenta al soltarlo y volver a apretarlo; una palanca torcida (drift) o
/// un gatillo que ya estaba abajo no cuentan hasta que se mueven de verdad.
///
/// Los botones se toman **al soltarlos**: mientras se mantienen, la navegación con el mando
/// (que convierte ✕/○ en Enter/Esc) no debe cerrar ni relanzar nada, y al soltar ya no queda
/// nada apretado.
#[derive(Debug, Clone, Copy)]
pub struct Captura {
    base: ControllerState,
    espera: Espera,
    /// Botón apretado que se asigna al soltarlo.
    pendiente: Option<u32>,
}

impl Captura {
    pub fn nueva(inicio: &ControllerState, espera: Espera) -> Self {
        Self {
            base: *inicio,
            espera,
            pendiente: None,
        }
    }

    /// El botón que se está manteniendo (se asigna al soltarlo o al acabarse el tiempo).
    pub fn pendiente(&self) -> Option<Fuente> {
        self.pendiente.map(Fuente::Boton)
    }

    pub fn espera(&self) -> Espera {
        self.espera
    }

    /// Mira el estado actual. Devuelve lo capturado, si ya hay algo.
    pub fn mirar(&mut self, ahora: &ControllerState) -> Option<Capturado> {
        let hallado = match self.espera {
            Espera::Entrada => self.entrada(ahora).map(Capturado::Fuente),
            Espera::Palanca => self.palanca(ahora).map(Capturado::Palanca),
        };
        // Lo que se soltó o volvió al centro deja de ser «de antes».
        self.base.buttons &= ahora.buttons;
        self.base.l2_state = self.base.l2_state.min(ahora.l2_state);
        self.base.r2_state = self.base.r2_state.min(ahora.r2_state);
        let menor = |b: i16, a: i16| {
            if a.unsigned_abs() < b.unsigned_abs() {
                a
            } else {
                b
            }
        };
        self.base.left_x = menor(self.base.left_x, ahora.left_x);
        self.base.left_y = menor(self.base.left_y, ahora.left_y);
        self.base.right_x = menor(self.base.right_x, ahora.right_x);
        self.base.right_y = menor(self.base.right_y, ahora.right_y);
        hallado
    }

    fn entrada(&mut self, ahora: &ControllerState) -> Option<Fuente> {
        if let Some(b) = self.pendiente {
            if ahora.buttons & b == 0 {
                self.pendiente = None;
                return Some(Fuente::Boton(b));
            }
            return None;
        }
        // Botones primero (el de número más bajo si hay varios a la vez).
        let nuevos = ahora.buttons & !self.base.buttons & 0xFFFF;
        if nuevos != 0 {
            self.pendiente = Some(1 << nuevos.trailing_zeros());
            return None;
        }
        for (g, a, b) in [
            (Gatillo::L2, ahora.l2_state, self.base.l2_state),
            (Gatillo::R2, ahora.r2_state, self.base.r2_state),
        ] {
            let (a, b) = (f32::from(a) / 255.0, f32::from(b) / 255.0);
            if a >= UMBRAL_CAPTURA && a - b >= MOVIMIENTO_CAPTURA {
                return Some(Fuente::Gatillo(g));
            }
        }
        let mut mejor: Option<(f32, Fuente)> = None;
        for e in Eje::TODOS {
            let (a, b) = (
                f32::from(e.valor(ahora)) / 32767.0,
                f32::from(e.valor(&self.base)) / 32767.0,
            );
            if a.abs() >= UMBRAL_CAPTURA
                && (a - b).abs() >= MOVIMIENTO_CAPTURA
                && mejor.is_none_or(|(m, _)| a.abs() > m)
            {
                let s = if a > 0.0 { Sentido::Pos } else { Sentido::Neg };
                mejor = Some((a.abs(), Fuente::Eje(e, s)));
            }
        }
        mejor.map(|(_, f)| f)
    }

    fn palanca(&self, ahora: &ControllerState) -> Option<Palanca> {
        let fuerza = |p: Palanca, s: &ControllerState| {
            let (x, y) = p.posicion(s);
            (f32::from(x) / 32767.0).hypot(f32::from(y) / 32767.0)
        };
        let mut mejor: Option<(f32, Palanca)> = None;
        for p in [Palanca::Izq, Palanca::Der] {
            let (a, b) = (fuerza(p, ahora), fuerza(p, &self.base));
            if a >= UMBRAL_CAPTURA
                && a - b >= MOVIMIENTO_CAPTURA
                && mejor.is_none_or(|(m, _)| a > m)
            {
                mejor = Some((a, p));
            }
        }
        mejor.map(|(_, p)| p)
    }
}

// ---------------------------------------------------------------------------
// Perfiles
// ---------------------------------------------------------------------------

/// Largo máximo del nombre de un perfil (en caracteres).
pub const NOMBRE_MAX: usize = 40;

/// Por qué no vale un nombre de perfil.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NombreInvalido {
    Vacio,
    Largo,
    Caracteres,
    Repetido,
}

impl fmt::Display for NombreInvalido {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            NombreInvalido::Vacio => "empty name",
            NombreInvalido::Largo => "name too long",
            NombreInvalido::Caracteres => "name has control characters",
            NombreInvalido::Repetido => "name already in use",
        })
    }
}

/// El nombre limpio (sin espacios a los lados) si vale: no vacío, hasta [`NOMBRE_MAX`]
/// caracteres, sin caracteres de control y sin repetir otro de `existentes` (sin distinguir
/// mayúsculas).
pub fn validar_nombre<'a>(
    nombre: &str,
    existentes: impl IntoIterator<Item = &'a str>,
) -> Result<String, NombreInvalido> {
    let limpio = nombre.trim();
    if limpio.is_empty() {
        return Err(NombreInvalido::Vacio);
    }
    if limpio.chars().count() > NOMBRE_MAX {
        return Err(NombreInvalido::Largo);
    }
    if limpio.chars().any(char::is_control) {
        return Err(NombreInvalido::Caracteres);
    }
    let minus = limpio.to_lowercase();
    if existentes
        .into_iter()
        .any(|e| e.trim().to_lowercase() == minus)
    {
        return Err(NombreInvalido::Repetido);
    }
    Ok(limpio.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn estado() -> ControllerState {
        ControllerState::default()
    }

    #[test]
    fn destinos_unicos_con_nombre_y_grupo() {
        let mut vistos = std::collections::HashSet::new();
        for d in DESTINOS {
            assert!(vistos.insert(d), "destino repetido {d:#x}");
            let n = nombre_ini(d).expect("nombre");
            assert_eq!(destino_de_nombre(n), Some(d));
            assert!(grupo(d).is_some());
            assert!(Fuente::por_defecto(d).is_some());
            assert_eq!(Fuente::por_defecto(d).unwrap().destino_natural(), d);
        }
        // Los mismos que los de fábrica del teclado (keymap/*).
        assert_eq!(KeyboardMapper::cpp_defaults().key_map.len(), DESTINOS.len());
        assert_eq!(grupo(BUTTON_L3), Some(Grupo::Palancas));
        assert_eq!(grupo(ANALOG_BUTTON_R2), Some(Grupo::Gatillos));
        assert_eq!(grupo(ext::MISC1), None);
    }

    #[test]
    fn tokens_de_ida_y_vuelta() {
        for d in DESTINOS {
            let f = Fuente::por_defecto(d).unwrap();
            assert_eq!(Fuente::desde_token(&f.token()), Some(f), "{}", f.token());
        }
        assert_eq!(Fuente::Boton(BUTTON_CROSS).token(), "b.cross");
        assert_eq!(Fuente::Eje(Eje::IzqY, Sentido::Neg).token(), "a.ly-");
        assert_eq!(
            Fuente::desde_token("t.r2"),
            Some(Fuente::Gatillo(Gatillo::R2))
        );
        for malo in ["", "b.", "b.l2", "a.lx", "a.lz+", "x.cross", "a.+", "t.l3"] {
            assert_eq!(Fuente::desde_token(malo), None, "{malo}");
        }
    }

    #[test]
    fn conflictos_intercambiar_y_mover() {
        let mut m = MapaTeclado::de_fabrica();
        // Return es ✕ de fábrica; asignarlo a ○ choca con ✕.
        assert_eq!(m.conflictos(BUTTON_MOON, Key::Return), vec![BUTTON_CROSS]);
        let tocados = m.asignar(BUTTON_MOON, Some(Key::Return), Resolver::Intercambiar);
        assert_eq!(tocados, vec![BUTTON_CROSS]);
        assert_eq!(m.entrada(BUTTON_MOON), Some(Key::Return));
        assert_eq!(m.entrada(BUTTON_CROSS), Some(Key::Backspace));

        let tocados = m.asignar(BUTTON_BOX, Some(Key::Return), Resolver::Mover);
        assert_eq!(tocados, vec![BUTTON_MOON]);
        assert_eq!(m.entrada(BUTTON_BOX), Some(Key::Return));
        assert_eq!(m.entrada(BUTTON_MOON), None);

        // Sin conflicto no toca nada más; borrar deja el destino sin tecla.
        assert!(m
            .asignar(BUTTON_PS, Some(Key::F9), Resolver::Mover)
            .is_empty());
        m.asignar(BUTTON_PS, None, Resolver::Mover);
        assert_eq!(m.entrada(BUTTON_PS), None);
        assert_eq!(m.valor_ini(BUTTON_PS), "");
    }

    #[test]
    fn teclado_desde_keymap_viejo() {
        // Lo que devuelve `Settings::controller_mapping()` con dos teclas cambiadas por el
        // usuario, una vaciada y una que este cliente no entiende.
        let mut keymap: Vec<(u32, String)> = DESTINOS
            .iter()
            .map(|d| (*d, MapaTeclado::de_fabrica().valor_ini(*d)))
            .collect();
        let poner = |k: &mut Vec<(u32, String)>, d: u32, v: &str| {
            k.iter_mut().find(|(b, _)| *b == d).unwrap().1 = v.to_owned();
        };
        poner(&mut keymap, BUTTON_CROSS, "Space");
        poner(&mut keymap, BUTTON_PYRAMID, "Q");
        poner(&mut keymap, BUTTON_SHARE, "");
        poner(&mut keymap, BUTTON_TOUCHPAD, "Meta+F13");
        let m = MapaTeclado::desde_keymap(&keymap);
        assert_eq!(m.entrada(BUTTON_CROSS), Some(Key::Space));
        assert_eq!(m.entrada(BUTTON_PYRAMID), Some(Key::Q));
        assert_eq!(m.entrada(BUTTON_SHARE), None);
        assert_eq!(m.entrada(BUTTON_TOUCHPAD), None);
        assert_eq!(m.entrada(BUTTON_MOON), Some(Key::Backspace));
        // El mapper del stream: Space da ✕ y Return ya no da nada.
        let mapper = m.mapper();
        let s = mapper.apply_keyboard_state(&[Key::Space].into_iter().collect());
        assert_eq!(s.buttons, BUTTON_CROSS);
        let s = mapper.apply_keyboard_state(&[Key::Return].into_iter().collect());
        assert_eq!(s.buttons, 0);
        // De fábrica, igual que el mapper de siempre.
        assert_eq!(
            MapaTeclado::de_fabrica().mapper(),
            KeyboardMapper::cpp_defaults()
        );
    }

    #[test]
    fn mapa_de_fabrica_no_cambia_nada() {
        let m = MapaMando::default();
        assert!(m.es_por_defecto());
        let mut s = estado();
        s.buttons = BUTTON_CROSS | BUTTON_L1 | BUTTON_PS;
        s.l2_state = 200;
        s.left_x = -32768;
        s.left_y = 1234;
        s.right_x = 32767;
        s.right_y = -5;
        s.gyro_x = 0.5;
        assert!(m.aplicar(&s, 0).equals(&s));
        // Con zona muerta general pero sin asignación propia, solo cambian las palancas.
        (s.right_x, s.right_y) = (900, -5);
        let out = m.aplicar(&s, 10);
        assert_eq!(out.buttons, s.buttons);
        assert_eq!(out.l2_state, 200);
        assert_eq!(
            (out.right_x, out.right_y),
            (0, 0),
            "dentro de la zona muerta"
        );
        assert!(
            out.left_x <= -32700,
            "a fondo sigue casi a fondo: {}",
            out.left_x
        );
    }

    #[test]
    fn mapa_intercambia_botones_y_gatillos() {
        let mut m = MapaMando::default();
        m.fuentes.asignar(
            BUTTON_CROSS,
            Some(Fuente::Boton(BUTTON_MOON)),
            Resolver::Intercambiar,
        );
        assert_eq!(
            m.fuentes.entrada(BUTTON_MOON),
            Some(Fuente::Boton(BUTTON_CROSS))
        );
        // L1 ← gatillo R2 (analógico a digital, desde la mitad) y R2 ← L1 (0 o 255).
        m.fuentes.asignar(
            BUTTON_L1,
            Some(Fuente::Gatillo(Gatillo::R2)),
            Resolver::Mover,
        );
        m.fuentes.asignar(
            ANALOG_BUTTON_R2,
            Some(Fuente::Boton(BUTTON_L1)),
            Resolver::Mover,
        );
        let mut s = estado();
        s.buttons = BUTTON_MOON | BUTTON_L1;
        s.r2_state = 100;
        let out = m.aplicar(&s, 0);
        assert_eq!(out.buttons, BUTTON_CROSS);
        assert_eq!(out.r2_state, 255);
        s.r2_state = 200;
        s.buttons = 0;
        let out = m.aplicar(&s, 0);
        assert_eq!(out.buttons, BUTTON_L1);
        assert_eq!(out.r2_state, 0);
    }

    #[test]
    fn mapa_palancas_cambiadas_e_invertidas() {
        let mut m = MapaMando::default();
        m.asignar_palanca(Palanca::Izq, Palanca::Der);
        let mut s = estado();
        (s.left_x, s.left_y) = (1000, 2000);
        (s.right_x, s.right_y) = (-30000, 15000);
        let out = m.aplicar(&s, 0);
        assert_eq!((out.left_x, out.left_y), (-30000, 15000));
        assert_eq!((out.right_x, out.right_y), (1000, 2000));
        // Invertir la vertical de la izquierda.
        m.invertir_vertical(Palanca::Izq);
        let out = m.aplicar(&s, 0);
        assert_eq!((out.left_x, out.left_y), (-30000, -15000));
        // La cruceta como palanca: arriba = Y negativa a fondo.
        let mut m = MapaMando::default();
        m.fuentes.asignar(
            ext::ANALOG_STICK_RIGHT_Y_UP,
            Some(Fuente::Boton(BUTTON_DPAD_UP)),
            Resolver::Mover,
        );
        let mut s = estado();
        s.buttons = BUTTON_DPAD_UP;
        let out = m.aplicar(&s, 0);
        assert_eq!(out.right_y, -32767);
        // Una entrada da un solo destino: con «Mover», la cruceta arriba queda libre.
        assert_eq!(m.fuentes.entrada(BUTTON_DPAD_UP), None);
        assert_eq!(out.buttons & BUTTON_DPAD_UP, 0);
    }

    #[test]
    fn pares_de_ida_y_vuelta() {
        let mut m = MapaMando::default();
        m.fuentes.asignar(BUTTON_PS, None, Resolver::Mover);
        m.fuentes.asignar(
            BUTTON_BOX,
            Some(Fuente::Eje(Eje::DerX, Sentido::Neg)),
            Resolver::Mover,
        );
        m.zona_muerta = [Some(12), None];
        m.rango = [100, 90];
        let pares = m.a_pares();
        assert!(pares.contains(&("ps".into(), String::new())));
        assert!(pares.contains(&("zona_izq".into(), "12".into())));
        assert!(!pares.iter().any(|(k, _)| k == "zona_der"));
        assert_eq!(MapaMando::desde_pares(&pares), m);
        // Valores raros: se ignoran o se acotan.
        let raro = MapaMando::desde_pares(&[
            ("cross", "x.y"),
            ("zona_der", "150"),
            ("rango_izq", "3"),
            ("perfil", "Mi perfil"),
        ]);
        assert_eq!(
            raro.fuentes.entrada(BUTTON_CROSS),
            Some(Fuente::Boton(BUTTON_CROSS))
        );
        assert_eq!(raro.zona_muerta, [None, Some(ZONA_MAX)]);
        assert_eq!(raro.rango[0], RANGO_MIN);
    }

    #[test]
    fn zona_muerta_radial_y_recorrido() {
        assert_eq!(procesar_palanca(1234, -5678, 0, 100), (1234, -5678));
        // Dentro de la zona: centro.
        assert_eq!(procesar_palanca(3000, 0, 10, 100), (0, 0));
        // A fondo sigue a fondo; a la mitad se reescala.
        assert_eq!(procesar_palanca(32767, 0, 10, 100), (32767, 0));
        let (x, _) = procesar_palanca((0.55 * 32767.0) as i16, 0, 10, 100);
        assert!((f32::from(x) / 32767.0 - 0.5).abs() < 0.002, "{x}");
        // Radial: un eje pequeño no se pierde si la palanca está fuera de la zona.
        let (x, y) = procesar_palanca(16000, 2000, 10, 100);
        assert!(x > 0 && y > 0, "{x} {y}");
        assert_eq!(procesar_palanca(2500, 2500, 20, 100), (0, 0));
        // Recorrido 80: al 80 % ya da el máximo; 120: a fondo no llega.
        let (x, _) = procesar_palanca((0.8 * 32767.0) as i16, 0, 0, 80);
        assert!(x >= 32760, "{x}");
        let (x, _) = procesar_palanca(32767, 0, 0, 120);
        assert!((f32::from(x) / 32767.0 - 1.0 / 1.2).abs() < 0.002, "{x}");
    }

    #[test]
    fn zona_propia_gana_a_la_general() {
        let mut m = MapaMando::default();
        assert_eq!(m.zona(Palanca::Izq, 15), 15);
        m.zona_muerta[0] = Some(0);
        assert_eq!(m.zona(Palanca::Izq, 15), 0);
        assert_eq!(m.zona(Palanca::Der, 15), 15);
    }

    #[test]
    fn captura_ignora_lo_que_ya_estaba() {
        let mut inicio = estado();
        inicio.buttons = BUTTON_CROSS; // ✕ apretado al empezar (se eligió con ✕)
        inicio.left_x = 9000; // palanca con drift
        inicio.l2_state = 255; // gatillo que ya estaba abajo
        let mut c = Captura::nueva(&inicio, Espera::Entrada);
        assert_eq!(c.mirar(&inicio), None);
        // Mover un poco la palanca torcida no cuenta.
        let mut s = inicio;
        s.left_x = 12000;
        assert_eq!(c.mirar(&s), None);
        // Soltar y volver a apretar ✕ sí, y cuenta al soltarlo.
        s.buttons = 0;
        assert_eq!(c.mirar(&s), None);
        s.buttons = BUTTON_CROSS;
        assert_eq!(c.mirar(&s), None);
        assert_eq!(c.pendiente(), Some(Fuente::Boton(BUTTON_CROSS)));
        // Mientras se mantiene, otro botón o una palanca no lo cambian.
        s.buttons = BUTTON_CROSS | BUTTON_MOON;
        s.right_x = 32767;
        assert_eq!(c.mirar(&s), None);
        s.buttons = BUTTON_MOON;
        assert_eq!(
            c.mirar(&s),
            Some(Capturado::Fuente(Fuente::Boton(BUTTON_CROSS)))
        );
        assert_eq!(c.pendiente(), None);
    }

    #[test]
    fn captura_de_gatillos_y_palancas() {
        let base = estado();
        let mut c = Captura::nueva(&base, Espera::Entrada);
        let mut s = base;
        s.r2_state = 100;
        assert_eq!(c.mirar(&s), None, "poco recorrido");
        s.r2_state = 240;
        assert_eq!(
            c.mirar(&s),
            Some(Capturado::Fuente(Fuente::Gatillo(Gatillo::R2)))
        );

        let mut c = Captura::nueva(&base, Espera::Entrada);
        let mut s = base;
        s.right_y = -30000;
        s.right_x = 8000;
        assert_eq!(
            c.mirar(&s),
            Some(Capturado::Fuente(Fuente::Eje(Eje::DerY, Sentido::Neg)))
        );

        let mut c = Captura::nueva(&base, Espera::Palanca);
        let mut s = base;
        s.buttons = BUTTON_CROSS;
        assert_eq!(
            c.mirar(&s),
            None,
            "esperando una palanca, los botones no cuentan"
        );
        s.left_x = -25000;
        s.left_y = -10000;
        assert_eq!(c.mirar(&s), Some(Capturado::Palanca(Palanca::Izq)));
    }

    #[test]
    fn nombres_de_perfil() {
        let hay = ["Carreras", "Mando de la sala"];
        assert_eq!(validar_nombre("  Lucha ", hay), Ok("Lucha".into()));
        assert_eq!(validar_nombre("   ", hay), Err(NombreInvalido::Vacio));
        assert_eq!(
            validar_nombre("carreras", hay),
            Err(NombreInvalido::Repetido)
        );
        assert_eq!(validar_nombre("a\tb", hay), Err(NombreInvalido::Caracteres));
        let largo = "ñ".repeat(NOMBRE_MAX + 1);
        assert_eq!(validar_nombre(&largo, hay), Err(NombreInvalido::Largo));
        assert!(validar_nombre(&"ñ".repeat(NOMBRE_MAX), hay).is_ok());
    }

    #[test]
    fn clave_de_dispositivo() {
        assert_eq!(clave_dispositivo(Some(0x045e), Some(0x028e)), "045e-028e");
        assert_eq!(clave_dispositivo(None, Some(1)), "generico");
        assert_eq!(clave_dispositivo(Some(0), Some(0)), "generico");
    }
}
