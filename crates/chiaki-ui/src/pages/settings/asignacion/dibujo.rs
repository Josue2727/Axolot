//! El dibujo del mando de «Configurar controles…».
//!
//! El cuerpo es una plantilla SVG propia (`assets/mandos/mandos.svg`, con los colores del tema,
//! ver [`crate::plantilla_svg`]); encima van los lugares que se tocan (botones, cruceta,
//! palancas, gatillos), hechos con elementos de gpui para que se iluminen en vivo y se puedan
//! elegir con el mouse. Cada lugar es el destino que de fábrica sale de ese botón físico: tocar
//! ✕ (o A) pide la entrada que hará de ✕.
//!
//! Hay tres cuerpos y tres juegos de rótulos: símbolos (✕ ○ □ △), letras (A B X Y) y letras al
//! revés (B A Y X, con A a la derecha). El teclado usa el cuerpo con símbolos: es lo que recibe
//! la consola.

use chiaki_core::controller::{
    ControllerState, BUTTON_BOX, BUTTON_CROSS, BUTTON_DPAD_DOWN, BUTTON_DPAD_LEFT,
    BUTTON_DPAD_RIGHT, BUTTON_DPAD_UP, BUTTON_L1, BUTTON_L3, BUTTON_MOON, BUTTON_OPTIONS,
    BUTTON_PS, BUTTON_PYRAMID, BUTTON_R1, BUTTON_R3, BUTTON_SHARE, BUTTON_TOUCHPAD,
};
use chiaki_i18n::t;
use chiaki_input::asignacion::{self as a, Fuente, Gatillo, Palanca, Sentido};
use chiaki_input::GamepadDeviceInfo;
use chiaki_settings::settings::buttons as ext;
use chiaki_settings::temas::{self, Tema};
use gpui::{
    div, px, svg, AnyElement, App, ClickEvent, Hsla, InteractiveElement as _, IntoElement as _,
    MouseButton, MouseDownEvent, ParentElement as _, StatefulInteractiveElement as _, Styled as _,
    StyledImage as _, Window,
};

use crate::plantilla_svg::{self as plantilla, con_luz, mezclar};
use crate::theme;

const PLANTILLA: &str = include_str!("../../../../assets/mandos/mandos.svg");
/// La caja de la plantilla (las coordenadas de los lugares están en ella).
pub(crate) const CAJA: (f32, f32) = (400.0, 296.0);

/// Cuerpo del mando.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Forma {
    /// Panel táctil grande y brillo a los lados.
    Simbolos,
    /// Barra de luz arriba, panel más chico.
    SimbolosBarra,
    /// Palanca izquierda arriba y cruceta abajo.
    Letras,
}

impl Forma {
    pub(crate) const TODAS: [Forma; 3] = [Forma::Simbolos, Forma::SimbolosBarra, Forma::Letras];

    fn id(self) -> &'static str {
        match self {
            Forma::Simbolos => "simbolos",
            Forma::SimbolosBarra => "simbolos-barra",
            Forma::Letras => "letras",
        }
    }
}

/// Qué dicen los botones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rotulos {
    /// ✕ ○ □ △.
    Simbolos,
    /// A abajo, B derecha, X izquierda, Y arriba.
    Letras,
    /// B abajo, A derecha, Y izquierda, X arriba.
    LetrasInvertidas,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Modelo {
    pub forma: Forma,
    pub rotulos: Rotulos,
}

impl Modelo {
    pub(crate) const TECLADO: Modelo = Modelo {
        forma: Forma::Simbolos,
        rotulos: Rotulos::Simbolos,
    };

    /// Texto del tipo para el selector de dispositivo (sin marcas).
    pub(crate) fn tipo(self) -> &'static str {
        match self.rotulos {
            Rotulos::Simbolos => t!("asignacion.tipo.simbolos"),
            Rotulos::Letras => t!("asignacion.tipo.letras"),
            Rotulos::LetrasInvertidas => t!("asignacion.tipo.letras_invertidas"),
        }
    }
}

/// El modelo de un mando por su fabricante (VID) y, en los de símbolos, por si es de los de
/// panel grande. Sin datos: letras (lo que da SDL para un mando cualquiera).
pub(crate) fn modelo(info: &GamepadDeviceInfo) -> Modelo {
    match info.vendor_id {
        Some(0x054c) => Modelo {
            forma: if info.is_dualsense || info.is_dualsense_edge {
                Forma::Simbolos
            } else {
                Forma::SimbolosBarra
            },
            rotulos: Rotulos::Simbolos,
        },
        Some(0x057e) => Modelo {
            forma: Forma::Letras,
            rotulos: Rotulos::LetrasInvertidas,
        },
        _ => Modelo {
            forma: Forma::Letras,
            rotulos: Rotulos::Letras,
        },
    }
}

/// El botón de la PS que da cada botón de la cara (abajo, derecha, izquierda, arriba), como lo
/// lee el backend (`chiaki_input::sdl`): con letras al revés, por la letra salvo «Botones por
/// posición».
pub(crate) fn caras(m: Modelo, por_posicion: bool) -> [u32; 4] {
    if m.rotulos == Rotulos::LetrasInvertidas && !por_posicion {
        [BUTTON_MOON, BUTTON_CROSS, BUTTON_PYRAMID, BUTTON_BOX]
    } else {
        [BUTTON_CROSS, BUTTON_MOON, BUTTON_BOX, BUTTON_PYRAMID]
    }
}

/// Un rótulo: un glifo propio (ruta de [`cargar`]) o un texto corto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rotulo {
    Glifo(&'static str),
    Texto(&'static str),
}

pub(crate) mod glifos {
    pub const CRUZ: &str = "mandos/glifo/cruz.svg";
    pub const CIRCULO: &str = "mandos/glifo/circulo.svg";
    pub const CUADRADO: &str = "mandos/glifo/cuadrado.svg";
    pub const TRIANGULO: &str = "mandos/glifo/triangulo.svg";
    pub const ARRIBA: &str = "mandos/glifo/arriba.svg";
    pub const ABAJO: &str = "mandos/glifo/abajo.svg";
    pub const IZQUIERDA: &str = "mandos/glifo/izquierda.svg";
    pub const DERECHA: &str = "mandos/glifo/derecha.svg";
    pub const MENU: &str = "mandos/glifo/menu.svg";
    pub const VISTA: &str = "mandos/glifo/vista.svg";
    pub const CENTRAL: &str = "mandos/glifo/central.svg";
    pub const MAS: &str = "mandos/glifo/mas.svg";
    pub const MENOS: &str = "mandos/glifo/menos.svg";
}

const TRAZO: &str = r##"fill="none" stroke="#000" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round""##;

/// Los glifos (una tinta, 24 × 24, como los íconos de la app).
fn glifo_svg(ruta: &str) -> Option<String> {
    let cuerpo = match ruta {
        glifos::CRUZ => format!(r##"<path d="M6.5 6.5 17.5 17.5M17.5 6.5 6.5 17.5" {TRAZO}/>"##),
        glifos::CIRCULO => format!(r##"<circle cx="12" cy="12" r="6.5" {TRAZO}/>"##),
        glifos::CUADRADO => {
            format!(r##"<rect x="6" y="6" width="12" height="12" rx="1" {TRAZO}/>"##)
        }
        glifos::TRIANGULO => format!(r##"<path d="M12 5.5 19 18H5Z" {TRAZO}/>"##),
        glifos::ARRIBA => r##"<path d="M12 6 19 17H5Z" fill="#000"/>"##.to_owned(),
        glifos::ABAJO => r##"<path d="M12 18 5 7H19Z" fill="#000"/>"##.to_owned(),
        glifos::IZQUIERDA => r##"<path d="M6 12 17 5V19Z" fill="#000"/>"##.to_owned(),
        glifos::DERECHA => r##"<path d="M18 12 7 19V5Z" fill="#000"/>"##.to_owned(),
        glifos::MENU => format!(r##"<path d="M6 8H18M6 12H18M6 16H18" {TRAZO}/>"##),
        glifos::VISTA => format!(
            r##"<rect x="4.5" y="6.5" width="10" height="8" rx="1.5" {TRAZO}/><path d="M9.5 17.5H19.5V9.5" {TRAZO}/>"##
        ),
        glifos::CENTRAL => format!(
            r##"<circle cx="12" cy="12" r="7" {TRAZO}/><circle cx="12" cy="12" r="2.5" fill="#000"/>"##
        ),
        glifos::MAS => format!(r##"<path d="M12 6V18M6 12H18" {TRAZO}/>"##),
        glifos::MENOS => format!(r##"<path d="M6 12H18" {TRAZO}/>"##),
        _ => return None,
    };
    Some(format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">{cuerpo}</svg>"##
    ))
}

const GLIFOS_CARA: [&str; 4] = [
    glifos::CRUZ,
    glifos::CIRCULO,
    glifos::CUADRADO,
    glifos::TRIANGULO,
];

/// El rótulo del botón de la cara en la posición `pos` (abajo, derecha, izquierda, arriba).
fn rotulo_cara(r: Rotulos, pos: usize) -> Rotulo {
    let pos = pos.min(3);
    match r {
        Rotulos::Simbolos => Rotulo::Glifo(GLIFOS_CARA[pos]),
        Rotulos::Letras => Rotulo::Texto(["A", "B", "X", "Y"][pos]),
        Rotulos::LetrasInvertidas => Rotulo::Texto(["B", "A", "Y", "X"][pos]),
    }
}

/// El nombre corto de un botón o gatillo del mando, como lo trae impreso (`None` si no tiene
/// uno propio: se usa el nombre del destino).
fn rotulo_boton(m: Modelo, por_posicion: bool, bit: u32) -> Option<Rotulo> {
    if let Some(pos) = caras(m, por_posicion).iter().position(|b| *b == bit) {
        return Some(rotulo_cara(m.rotulos, pos));
    }
    let r = m.rotulos;
    let texto = |s: [&'static str; 3]| {
        Some(Rotulo::Texto(match r {
            Rotulos::Simbolos => s[0],
            Rotulos::Letras => s[1],
            Rotulos::LetrasInvertidas => s[2],
        }))
    };
    match bit {
        BUTTON_L1 => texto(["L1", "LB", "L"]),
        BUTTON_R1 => texto(["R1", "RB", "R"]),
        BUTTON_L3 => texto(["L3", "LS", "LS"]),
        BUTTON_R3 => texto(["R3", "RS", "RS"]),
        BUTTON_DPAD_UP => Some(Rotulo::Glifo(glifos::ARRIBA)),
        BUTTON_DPAD_DOWN => Some(Rotulo::Glifo(glifos::ABAJO)),
        BUTTON_DPAD_LEFT => Some(Rotulo::Glifo(glifos::IZQUIERDA)),
        BUTTON_DPAD_RIGHT => Some(Rotulo::Glifo(glifos::DERECHA)),
        BUTTON_OPTIONS => Some(match r {
            Rotulos::LetrasInvertidas => Rotulo::Glifo(glifos::MAS),
            _ => Rotulo::Glifo(glifos::MENU),
        }),
        BUTTON_SHARE => Some(match r {
            Rotulos::LetrasInvertidas => Rotulo::Glifo(glifos::MENOS),
            _ => Rotulo::Glifo(glifos::VISTA),
        }),
        BUTTON_PS => Some(Rotulo::Glifo(glifos::CENTRAL)),
        _ => None,
    }
}

fn rotulo_gatillo(r: Rotulos, g: Gatillo) -> Rotulo {
    let i = match r {
        Rotulos::Simbolos => 0,
        Rotulos::Letras => 1,
        Rotulos::LetrasInvertidas => 2,
    };
    Rotulo::Texto(match g {
        Gatillo::L2 => ["L2", "LT", "ZL"][i],
        Gatillo::R2 => ["R2", "RT", "ZR"][i],
    })
}

/// Cómo se llama una entrada del mando en la lista: lo impreso en el botón si se puede, si no
/// el nombre del destino que da de fábrica.
pub(crate) fn nombre_fuente(m: Modelo, por_posicion: bool, f: Fuente) -> Rotulo {
    match f {
        Fuente::Boton(b) => rotulo_boton(m, por_posicion, b)
            .filter(|r| !matches!(r, Rotulo::Glifo(g) if !GLIFOS_CARA.contains(g)))
            .unwrap_or_else(|| Rotulo::Texto(super::nombre_destino(f.destino_natural()))),
        Fuente::Gatillo(g) => rotulo_gatillo(m.rotulos, g),
        Fuente::Eje(e, s) => {
            let vertical = matches!(e, a::Eje::IzqY | a::Eje::DerY);
            Rotulo::Texto(match (e.palanca(), vertical, s) {
                (Palanca::Izq, true, Sentido::Neg) => t!("asignacion.fuente.izq_arriba"),
                (Palanca::Izq, true, Sentido::Pos) => t!("asignacion.fuente.izq_abajo"),
                (Palanca::Izq, false, Sentido::Neg) => t!("asignacion.fuente.izq_izquierda"),
                (Palanca::Izq, false, Sentido::Pos) => t!("asignacion.fuente.izq_derecha"),
                (Palanca::Der, true, Sentido::Neg) => t!("asignacion.fuente.der_arriba"),
                (Palanca::Der, true, Sentido::Pos) => t!("asignacion.fuente.der_abajo"),
                (Palanca::Der, false, Sentido::Neg) => t!("asignacion.fuente.der_izquierda"),
                (Palanca::Der, false, Sentido::Pos) => t!("asignacion.fuente.der_derecha"),
            })
        }
    }
}

/// Qué pasa al tocar un lugar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Toque {
    /// Capturar este destino.
    Destino(u32),
    /// Capturar la palanca entera (con el teclado, dirección por dirección).
    Palanca(Palanca),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Figura {
    Redondo(f32),
    Caja(f32, f32),
    Palanca(f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Lugar {
    pub toque: Toque,
    pub x: f32,
    pub y: f32,
    pub figura: Figura,
    pub rotulo: Option<Rotulo>,
}

/// Dónde están las cosas en cada cuerpo (centros en la caja de la plantilla).
struct Medidas {
    gatillos: [(f32, f32); 2],
    hombros: [(f32, f32); 2],
    vista: (f32, f32),
    menu: (f32, f32),
    central: (f32, f32),
    panel: Option<(f32, f32, f32, f32)>,
    cruceta: (f32, f32),
    cara: (f32, f32),
    palancas: [(f32, f32); 2],
    clic_palanca: [(f32, f32); 2],
    sistema_redondo: bool,
}

fn medidas(f: Forma) -> Medidas {
    match f {
        Forma::Simbolos => Medidas {
            gatillos: [(92.0, 53.0), (308.0, 53.0)],
            hombros: [(92.0, 76.0), (308.0, 76.0)],
            vista: (136.0, 98.0),
            menu: (264.0, 98.0),
            central: (200.0, 186.0),
            panel: Some((200.0, 114.0, 104.0, 60.0)),
            cruceta: (95.0, 140.0),
            cara: (305.0, 140.0),
            palancas: [(148.0, 188.0), (252.0, 188.0)],
            clic_palanca: [(148.0, 234.0), (252.0, 234.0)],
            sistema_redondo: false,
        },
        Forma::SimbolosBarra => Medidas {
            gatillos: [(92.0, 53.0), (308.0, 53.0)],
            hombros: [(92.0, 78.0), (308.0, 78.0)],
            vista: (136.0, 94.0),
            menu: (264.0, 94.0),
            central: (200.0, 172.0),
            panel: Some((200.0, 114.0, 96.0, 52.0)),
            cruceta: (95.0, 140.0),
            cara: (305.0, 140.0),
            palancas: [(150.0, 190.0), (250.0, 190.0)],
            clic_palanca: [(150.0, 236.0), (250.0, 236.0)],
            sistema_redondo: false,
        },
        Forma::Letras => Medidas {
            gatillos: [(92.0, 53.0), (308.0, 53.0)],
            hombros: [(92.0, 78.0), (308.0, 78.0)],
            vista: (172.0, 142.0),
            menu: (228.0, 142.0),
            central: (200.0, 108.0),
            panel: None,
            cruceta: (150.0, 192.0),
            cara: (300.0, 142.0),
            palancas: [(100.0, 142.0), (250.0, 192.0)],
            clic_palanca: [(100.0, 186.0), (250.0, 236.0)],
            sistema_redondo: true,
        },
    }
}

/// Los lugares que se tocan en el dibujo de `m`.
pub(crate) fn lugares(m: Modelo, por_posicion: bool) -> Vec<Lugar> {
    let me = medidas(m.forma);
    let mut v = Vec::new();
    let mut boton = |d: u32, (x, y): (f32, f32), figura: Figura| {
        v.push(Lugar {
            toque: Toque::Destino(d),
            x,
            y,
            figura,
            rotulo: rotulo_boton(m, por_posicion, d),
        });
    };
    // Gatillos y hombros.
    boton(ext::ANALOG_L2, me.gatillos[0], Figura::Caja(46.0, 24.0));
    boton(ext::ANALOG_R2, me.gatillos[1], Figura::Caja(46.0, 24.0));
    boton(BUTTON_L1, me.hombros[0], Figura::Caja(60.0, 13.0));
    boton(BUTTON_R1, me.hombros[1], Figura::Caja(60.0, 13.0));
    // Sistema.
    let sistema = if me.sistema_redondo {
        Figura::Redondo(8.0)
    } else {
        Figura::Caja(11.0, 19.0)
    };
    boton(BUTTON_SHARE, me.vista, sistema);
    boton(BUTTON_OPTIONS, me.menu, sistema);
    boton(BUTTON_PS, me.central, Figura::Redondo(10.0));
    if let Some((x, y, w, h)) = me.panel {
        boton(BUTTON_TOUCHPAD, (x, y), Figura::Caja(w, h));
    }
    // Cruceta.
    let (cx, cy) = me.cruceta;
    boton(BUTTON_DPAD_UP, (cx, cy - 20.0), Figura::Caja(18.0, 20.0));
    boton(BUTTON_DPAD_DOWN, (cx, cy + 20.0), Figura::Caja(18.0, 20.0));
    boton(BUTTON_DPAD_LEFT, (cx - 20.0, cy), Figura::Caja(20.0, 18.0));
    boton(BUTTON_DPAD_RIGHT, (cx + 20.0, cy), Figura::Caja(20.0, 18.0));
    // Cara: abajo, derecha, izquierda, arriba.
    let (fx, fy) = me.cara;
    let lugares_cara = [
        (fx, fy + 23.0),
        (fx + 23.0, fy),
        (fx - 23.0, fy),
        (fx, fy - 23.0),
    ];
    for (bit, xy) in caras(m, por_posicion).into_iter().zip(lugares_cara) {
        boton(bit, xy, Figura::Redondo(12.0));
    }
    // Clic de las palancas.
    boton(BUTTON_L3, me.clic_palanca[0], Figura::Caja(26.0, 14.0));
    boton(BUTTON_R3, me.clic_palanca[1], Figura::Caja(26.0, 14.0));
    for (p, (x, y)) in [Palanca::Izq, Palanca::Der].into_iter().zip(me.palancas) {
        v.push(Lugar {
            toque: Toque::Palanca(p),
            x,
            y,
            figura: Figura::Palanca(22.0),
            rotulo: None,
        });
    }
    v
}

// --- Colores y assets ------------------------------------------------------------------------

/// Los colores de la plantilla para un tema.
fn colores(tema: &Tema) -> [(&'static str, u32); 6] {
    [
        ("cuerpo", con_luz(tema.surface2, 0.05)),
        ("cuerpo-2", tema.surface),
        ("hueco", mezclar(tema.surface, tema.sidebar, 0.6)),
        (
            "borde",
            mezclar(tema.text_secondary, tema.text_disabled, 0.5),
        ),
        ("luz", tema.accent_soft),
        ("sombra", tema.sidebar),
    ]
}

/// El SVG del cuerpo listo para rasterizar.
fn svg_cuerpo(forma: Forma, tema: &Tema, ancho: u32, alto: u32) -> String {
    let css = plantilla::estilo(colores(tema));
    plantilla::armar(PLANTILLA, "0 0 400 296", ancho, alto, &css, forma.id())
}

fn ruta_cuerpo(forma: Forma, tema: &Tema, ancho: f32, alto: f32) -> String {
    format!(
        "mandos/{}/{}/{}x{}.svg",
        forma.id(),
        tema.id,
        plantilla::px_entero(ancho),
        plantilla::px_entero(alto)
    )
}

/// El SVG de una ruta `mandos/…` (para la fuente de assets), o `None` si no es válida.
pub(crate) fn cargar(ruta: &str) -> Option<Vec<u8>> {
    if ruta.starts_with("mandos/glifo/") {
        return glifo_svg(ruta).map(String::into_bytes);
    }
    let mut partes = ruta.strip_prefix("mandos/")?.split('/');
    let id = partes.next()?;
    let forma = Forma::TODAS.into_iter().find(|f| f.id() == id)?;
    let tema = temas::encontrar(partes.next()?)?;
    let (ancho, alto) = plantilla::medida(partes.next()?)?;
    if partes.next().is_some() {
        return None;
    }
    Some(svg_cuerpo(forma, tema, ancho, alto).into_bytes())
}

// --- Dibujar ---------------------------------------------------------------------------------

/// Lo que hace falta para dibujar (lo arma [`super::vista`] cada cuadro).
pub(crate) struct Datos<'a> {
    pub modelo: Modelo,
    pub por_posicion: bool,
    pub teclado: bool,
    /// Lo que lee el dispositivo (con el teclado, lo que dan sus teclas).
    pub crudo: &'a ControllerState,
    /// Lo que recibiría la consola.
    pub salida: &'a ControllerState,
    /// Zona muerta y recorrido de cada palanca (% ).
    pub zonas: [u8; 2],
    /// Destinos con una entrada distinta de la de fábrica (punto de aviso).
    pub cambiados: &'a [u32],
    /// Destinos sin entrada.
    pub vacios: &'a [u32],
    /// El destino o la palanca elegidos (con el teclado o el mouse).
    pub elegido: Option<Toque>,
    /// Lo que se está capturando.
    pub capturando: Option<Toque>,
}

fn pintar_rotulo(r: Rotulo, tam: f32, color: Hsla) -> AnyElement {
    match r {
        Rotulo::Glifo(ruta) => svg()
            .path(ruta)
            .size(px(tam))
            .flex_none()
            .text_color(color)
            .into_any_element(),
        Rotulo::Texto(s) => div()
            .text_size(px((tam * 0.62).max(9.0)))
            .font_weight(gpui::FontWeight(theme::WEIGHT_HEADLINE))
            .text_color(color)
            .whitespace_nowrap()
            .child(s)
            .into_any_element(),
    }
}

/// El dibujo, de `ancho` px (el alto sale de la caja de la plantilla).
pub(crate) fn dibujo(d: &Datos<'_>, ancho: f32) -> AnyElement {
    let k = ancho / CAJA.0;
    let alto = CAJA.1 * k;
    let tema = temas::buscar(theme::actual().id);
    let mut raiz = div().relative().w(px(ancho)).h(px(alto)).flex_none().child(
        gpui::img(gpui::SharedString::from(ruta_cuerpo(
            d.modelo.forma,
            tema,
            ancho,
            alto,
        )))
        .absolute()
        .left_0()
        .top_0()
        .w(px(ancho))
        .h(px(alto))
        .object_fit(gpui::ObjectFit::Contain),
    );
    for (i, l) in lugares(d.modelo, d.por_posicion).into_iter().enumerate() {
        raiz = raiz.child(lugar(d, i, &l, k));
    }
    raiz.into_any_element()
}

fn lugar(d: &Datos<'_>, i: usize, l: &Lugar, k: f32) -> AnyElement {
    let elegido = d.elegido == Some(l.toque);
    let capturando = d.capturando == Some(l.toque);
    let (w, h, redondo) = match l.figura {
        Figura::Redondo(r) | Figura::Palanca(r) => (r * 2.0 * k, r * 2.0 * k, true),
        Figura::Caja(w, h) => (w * k, h * k, false),
    };
    let toque = l.toque;
    let base = div()
        .id(gpui::ElementId::Name(format!("asig-lugar-{i}").into()))
        .absolute()
        .left(px(l.x * k - w / 2.0))
        .top(px(l.y * k - h / 2.0))
        .w(px(w))
        .h(px(h))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_click(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            super::tocar(toque, window, cx);
        })
        .on_mouse_down(
            MouseButton::Right,
            move |_: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                super::quitar_toque(toque, window, cx);
            },
        );
    let base = if redondo {
        base.rounded_full()
    } else {
        base.rounded(px((4.0 * k).min(theme::RADIUS_SM)))
    };
    match (l.toque, l.figura) {
        (Toque::Palanca(p), _) => palanca(d, p, base, w, elegido, capturando),
        (Toque::Destino(dest), _) => boton(d, dest, l.rotulo, base, w, h, elegido, capturando),
    }
}

/// Borde de un lugar según su estado.
fn borde(elegido: bool, capturando: bool) -> (f32, Hsla) {
    if capturando {
        (2.0, theme::warn())
    } else if elegido {
        (2.0, theme::accent())
    } else {
        (
            1.0,
            mezclar_hsla(theme::text_secondary(), theme::text_disabled()),
        )
    }
}

fn mezclar_hsla(a: Hsla, b: Hsla) -> Hsla {
    plantilla::hsla(mezclar(plantilla::hex(a), plantilla::hex(b), 0.5))
}

#[allow(clippy::too_many_arguments)]
fn boton(
    d: &Datos<'_>,
    destino: u32,
    rotulo: Option<Rotulo>,
    base: gpui::Stateful<gpui::Div>,
    w: f32,
    h: f32,
    elegido: bool,
    capturando: bool,
) -> AnyElement {
    let fuente = Fuente::por_defecto(destino);
    // El mando se ilumina por lo que se aprieta en él; el teclado, por lo que dan sus teclas.
    let valor = fuente.map_or(0.0, |f| f.valor(if d.teclado { d.salida } else { d.crudo }));
    let apretado = valor >= a::UMBRAL_DIGITAL;
    let gatillo = matches!(fuente, Some(Fuente::Gatillo(_)));
    let (ancho_borde, color_borde) = borde(elegido, capturando);
    let fondo = if apretado && !gatillo {
        theme::accent()
    } else {
        theme::surface()
    };
    let tinta = if apretado && !gatillo {
        theme::accent_text()
    } else if d.vacios.contains(&destino) {
        theme::text_disabled()
    } else {
        theme::text_primary()
    };
    let tam = (w.min(h) * 0.78).clamp(9.0, 18.0);
    let mut el = base
        .bg(fondo)
        .border(px(ancho_borde))
        .border_color(color_borde)
        .hover(|s| s.border_color(theme::accent_soft()));
    if gatillo {
        // Lo que está apretado el gatillo, de abajo hacia arriba.
        el = el.child(
            div()
                .absolute()
                .left_0()
                .bottom_0()
                .w_full()
                .h(px((h - 2.0 * ancho_borde).max(0.0) * valor.clamp(0.0, 1.0)))
                .rounded(px(2.0))
                .bg(theme::accent().opacity(0.85)),
        );
    }
    if let Some(r) = rotulo {
        el = el.child(div().relative().child(pintar_rotulo(r, tam, tinta)));
    } else if destino == BUTTON_TOUCHPAD {
        el = el.child(
            div()
                .relative()
                .text_size(px(theme::SIZE_CAPTION))
                .text_color(theme::text_secondary())
                .child(t!("settings.controls.button.touchpad")),
        );
    }
    if d.cambiados.contains(&destino) || d.vacios.contains(&destino) {
        // Punto en la esquina: este destino no tiene la entrada de fábrica.
        let color = if d.vacios.contains(&destino) {
            theme::warn()
        } else {
            theme::accent_soft()
        };
        el = el.child(punto((w - 5.0, -4.0), color));
    }
    el.into_any_element()
}

fn punto((x, y): (f32, f32), color: Hsla) -> AnyElement {
    div()
        .absolute()
        .left(px(x))
        .top(px(y))
        .size(px(7.0))
        .rounded_full()
        .bg(color)
        .border_1()
        .border_color(theme::bg())
        .into_any_element()
}

fn palanca(
    d: &Datos<'_>,
    p: Palanca,
    base: gpui::Stateful<gpui::Div>,
    w: f32,
    elegido: bool,
    capturando: bool,
) -> AnyElement {
    let (ancho_borde, color_borde) = borde(elegido, capturando);
    let r = w / 2.0;
    let zona = f32::from(d.zonas[p.indice()].min(a::ZONA_MAX)) / 100.0;
    let pos = |s: &ControllerState| {
        let (x, y) = p.posicion(s);
        (f32::from(x) / 32767.0, f32::from(y) / 32767.0)
    };
    let punto_en = |(x, y): (f32, f32), tam: f32, color: Hsla| {
        div()
            .absolute()
            .left(px(r + x.clamp(-1.0, 1.0) * (r - tam / 2.0) - tam / 2.0))
            .top(px(r + y.clamp(-1.0, 1.0) * (r - tam / 2.0) - tam / 2.0))
            .size(px(tam))
            .rounded_full()
            .bg(color)
    };
    let mut el = base
        .bg(theme::surface())
        .border(px(ancho_borde))
        .border_color(color_borde)
        .hover(|s| s.border_color(theme::accent_soft()));
    if zona > 0.0 && !d.teclado {
        let rz = r * zona;
        el = el.child(
            div()
                .absolute()
                .left(px(r - rz))
                .top(px(r - rz))
                .size(px(rz * 2.0))
                .rounded_full()
                .bg(theme::warn().opacity(0.22))
                .border_1()
                .border_color(theme::warn().opacity(0.6)),
        );
    }
    if !d.teclado {
        // Dónde está la palanca de verdad (gris) y lo que recibe la consola (acento).
        el = el.child(punto_en(pos(d.crudo), 7.0, theme::text_secondary()));
    }
    el = el.child(punto_en(pos(d.salida), 10.0, theme::accent()));
    el.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plantilla_svg::{clases, contraste, guardar_revision, rasterizar};

    #[test]
    fn la_plantilla_tiene_cada_forma_y_sus_colores() {
        let vice = temas::buscar("vice");
        for f in Forma::TODAS {
            assert!(
                PLANTILLA.contains(&format!("<g id=\"{}\"", f.id())),
                "{f:?}"
            );
        }
        for c in clases(PLANTILLA) {
            let (_, rol) = c.split_once('-').expect("clase f-/s-/c-");
            assert!(
                colores(vice).iter().any(|(r, _)| *r == rol),
                "la clase {c} no tiene color"
            );
        }
        assert!(plantilla::estilo_de(PLANTILLA).is_some());
    }

    #[test]
    fn se_dibujan_en_todos_los_temas() {
        for t in temas::TEMAS {
            let borde = colores(t)[3].1;
            for fondo in [t.bg, t.surface] {
                assert!(contraste(borde, fondo) >= 3.0, "{}: contorno", t.id);
            }
            for f in Forma::TODAS {
                let px = rasterizar(&svg_cuerpo(f, t, 400, 296), 1.0);
                let opacos = px.pixels().iter().filter(|c| c.alpha() > 200).count();
                assert!(opacos > 30_000, "{f:?}/{}: casi vacío ({opacos})", t.id);
                guardar_revision(&format!("mando-{}-{}", f.id(), t.id), &px);
            }
        }
    }

    #[test]
    fn rutas_y_glifos() {
        let neon = temas::buscar("neon");
        let r = ruta_cuerpo(Forma::Letras, neon, 460.0, 340.4);
        assert_eq!(r, "mandos/letras/neon/460x340.svg");
        let s = String::from_utf8(cargar(&r).expect("válida")).unwrap();
        assert!(s.contains("<use href=\"#letras\"/>"));
        for mala in [
            "mandos/otra/neon/460x340.svg",
            "mandos/letras/nada/460x340.svg",
            "mandos/letras/neon/460x340",
            "mandos/glifo/nada.svg",
        ] {
            assert!(cargar(mala).is_none(), "{mala}");
        }
        for g in [
            glifos::CRUZ,
            glifos::CIRCULO,
            glifos::CUADRADO,
            glifos::TRIANGULO,
            glifos::ARRIBA,
            glifos::ABAJO,
            glifos::IZQUIERDA,
            glifos::DERECHA,
            glifos::MENU,
            glifos::VISTA,
            glifos::CENTRAL,
            glifos::MAS,
            glifos::MENOS,
        ] {
            let src = String::from_utf8(cargar(g).expect(g)).unwrap();
            let px = rasterizar(&src, 2.0);
            assert!(px.pixels().iter().any(|c| c.alpha() > 200), "{g}");
        }
    }

    #[test]
    fn lugares_dentro_y_sin_repetir() {
        for forma in Forma::TODAS {
            for rotulos in [
                Rotulos::Simbolos,
                Rotulos::Letras,
                Rotulos::LetrasInvertidas,
            ] {
                for por_posicion in [false, true] {
                    let m = Modelo { forma, rotulos };
                    let v = lugares(m, por_posicion);
                    for (i, l) in v.iter().enumerate() {
                        assert!(l.x > 0.0 && l.x < CAJA.0 && l.y > 0.0 && l.y < CAJA.1);
                        if let Toque::Destino(d) = l.toque {
                            assert!(a::DESTINOS.contains(&d), "{d:#x}");
                        }
                        assert!(v[..i].iter().all(|o| o.toque != l.toque), "{m:?}");
                    }
                    assert!(
                        v.iter()
                            .filter(|l| matches!(l.toque, Toque::Palanca(_)))
                            .count()
                            == 2
                    );
                }
            }
        }
    }

    #[test]
    fn modelos_y_caras() {
        let mut info = GamepadDeviceInfo::from_vid_pid(Some(0x054c), Some(0x0ce6));
        assert_eq!(modelo(&info).forma, Forma::Simbolos);
        info = GamepadDeviceInfo::from_vid_pid(Some(0x054c), Some(0x09cc));
        assert_eq!(modelo(&info).forma, Forma::SimbolosBarra);
        info = GamepadDeviceInfo::from_vid_pid(Some(0x057e), Some(0x2009));
        let n = modelo(&info);
        assert_eq!(n.rotulos, Rotulos::LetrasInvertidas);
        // Por la letra, el de la derecha (A) es ✕; por posición, el de abajo.
        assert_eq!(caras(n, false)[1], BUTTON_CROSS);
        assert_eq!(caras(n, true)[0], BUTTON_CROSS);
        assert_eq!(
            nombre_fuente(n, false, Fuente::Boton(BUTTON_CROSS)),
            Rotulo::Texto("A")
        );
        assert_eq!(
            nombre_fuente(n, true, Fuente::Boton(BUTTON_CROSS)),
            Rotulo::Texto("B")
        );
        let x = modelo(&GamepadDeviceInfo::from_vid_pid(None, None));
        assert_eq!(x.rotulos, Rotulos::Letras);
        assert_eq!(
            nombre_fuente(x, false, Fuente::Gatillo(Gatillo::R2)),
            Rotulo::Texto("RT")
        );
        assert_eq!(
            nombre_fuente(Modelo::TECLADO, false, Fuente::Boton(BUTTON_MOON)),
            Rotulo::Glifo(glifos::CIRCULO)
        );
    }
}
