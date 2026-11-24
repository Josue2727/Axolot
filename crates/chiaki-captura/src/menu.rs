// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Menú rápido del visor: Tab, clic derecho o Select + RB en el mando. Aquí solo va la lógica y
//! la geometría (la misma para dibujar y para el ratón); se dibuja en la capa privada
//! ([`crate::capa`]), así que no sale en la grabación ni en lo que compartes en Discord.

/// Todo lo que el visor sabe hacer (desde el teclado o desde el menú).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accion {
    Clip,
    Captura,
    Grabar,
    /// Abre la carpeta de las grabaciones y clips.
    Grabaciones,
    Streamer,
    Mando,
    Colores,
    /// Nitidez AMD FidelityFX CAS: cambia de nivel (F5); ← → en su fila.
    Nitidez,
    NitidezMas,
    NitidezMenos,
    Sonido,
    VolumenMas,
    VolumenMenos,
    Estadisticas,
    PantallaCompleta,
    QuitarPantallaCompleta,
    Ayuda,
    Limpio,
    Salir,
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
    /// Carpeta de las grabaciones, abreviada para la fila.
    pub carpeta: String,
    pub streamer: bool,
    pub mando: EstadoMando,
    pub colores: String,
    /// Nivel de nitidez AMD (Apagada, Suave, Media, Fuerte).
    pub nitidez: String,
    pub silencio: bool,
    /// Volumen del audio de la consola (0–100 %).
    pub volumen: u32,
    pub estadisticas: bool,
    pub completa: bool,
}

/// Una fila del menú.
#[derive(Clone, Debug, PartialEq)]
pub struct Fila {
    pub accion: Accion,
    pub texto: &'static str,
    pub valor: String,
    /// Atajo de teclado equivalente (se muestra en gris).
    pub tecla: &'static str,
}

pub fn filas(d: &Datos) -> Vec<Fila> {
    let si_no = |v: bool| if v { "Sí" } else { "No" }.to_owned();
    let fila = |accion, texto, valor: String, tecla| Fila {
        accion,
        texto,
        valor,
        tecla,
    };
    vec![
        fila(
            Accion::Clip,
            "Guardar clip (últimos 30 s)",
            if d.clips {
                String::new()
            } else {
                "OBS apagado".into()
            },
            "F9",
        ),
        fila(Accion::Captura, "Captura de pantalla", String::new(), "F12"),
        fila(
            Accion::Grabar,
            "Grabar la partida",
            match d.grabando {
                Some(true) => "Grabando".into(),
                Some(false) => "No".into(),
                None => "…".into(),
            },
            "",
        ),
        fila(
            Accion::Grabaciones,
            "Abrir grabaciones",
            d.carpeta.clone(),
            "",
        ),
        fila(Accion::Streamer, "Modo streamer", si_no(d.streamer), ""),
        fila(
            Accion::Mando,
            "Mando del PC → PS5",
            match d.mando {
                EstadoMando::Apagado => "Apagado en Ajustes",
                EstadoMando::Esperando => "Pulsa un botón",
                EstadoMando::Conectando => "Conectando…",
                EstadoMando::Conectado => "Conectado",
                EstadoMando::Pausado => "Desconectado",
            }
            .into(),
            "",
        ),
        fila(Accion::Colores, "Colores", d.colores.clone(), "F2"),
        fila(
            Accion::Nitidez,
            "Nitidez AMD (CAS)",
            d.nitidez.clone(),
            "F5 · ← →",
        ),
        fila(
            Accion::Sonido,
            "Volumen",
            if d.silencio {
                "Silenciado".into()
            } else {
                format!("{} %", d.volumen)
            },
            "← →",
        ),
        fila(
            Accion::Estadisticas,
            "Estadísticas (solo tú)",
            si_no(d.estadisticas),
            "F4",
        ),
        fila(
            Accion::PantallaCompleta,
            "Pantalla completa",
            si_no(d.completa),
            "F11",
        ),
        fila(Accion::Salir, "Salir", String::new(), "Ctrl+Q"),
    ]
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

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Menu {
    pub abierto: bool,
    pub sel: usize,
}

impl Menu {
    /// Aplica una tecla; devuelve la acción elegida (con `Aceptar`).
    pub fn tecla(&mut self, t: TeclaMenu, filas: &[Fila]) -> Option<Accion> {
        let n = filas.len().max(1);
        match t {
            TeclaMenu::Alternar => self.abierto = !self.abierto,
            _ if !self.abierto => {}
            TeclaMenu::Arriba => self.sel = (self.sel + n - 1) % n,
            TeclaMenu::Abajo => self.sel = (self.sel + 1) % n,
            TeclaMenu::Cerrar => self.abierto = false,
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
const ANCHO_PANEL: f32 = 600.0;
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
    pub filas: Vec<Rect>,
    pub pie: Rect,
}

/// Geometría del menú para un área de `ancho`×`alto` en unidades de referencia.
pub fn disponer(ancho: f32, alto: f32, n: usize) -> Disposicion {
    let h = ALTO_TITULO + ALTO_FILA * n as f32 + ALTO_PIE + 16.0;
    let x = MARGEN.min((ancho - ANCHO_PANEL).max(0.0) / 2.0);
    let y = ((alto - h) / 2.0).max(8.0);
    let panel = Rect {
        x,
        y,
        w: ANCHO_PANEL,
        h,
    };
    let titulo = Rect {
        x: x + 28.0,
        y,
        w: ANCHO_PANEL - 56.0,
        h: ALTO_TITULO,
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
        filas,
        pie,
    }
}

/// Fila bajo el ratón (coordenadas de la ventana en píxeles reales).
pub fn fila_en(ancho: f32, alto: f32, n: usize, x: f32, y: f32) -> Option<usize> {
    let e = escala(ancho, alto);
    let d = disponer(ancho / e, alto / e, n);
    d.filas.iter().position(|r| r.contiene(x / e, y / e))
}

pub const PIE: &str = "↑↓ elegir · ←→ ajustar · A / Enter aceptar · B / Esc cerrar\n\
                        Select + RB o Tab: menú · Select + LB o F12: captura";

#[cfg(test)]
mod tests {
    use super::*;

    fn datos() -> Datos {
        Datos {
            clips: true,
            grabando: Some(true),
            carpeta: "Grabaciones".into(),
            streamer: false,
            mando: EstadoMando::Conectado,
            colores: "BT.709 limitado".into(),
            nitidez: "Media".into(),
            silencio: false,
            volumen: 100,
            estadisticas: false,
            completa: true,
        }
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
        assert_eq!(valor(&f, Accion::Grabar), "Grabando");
        assert_eq!(valor(&f, Accion::Mando), "Conectado");
        assert_eq!(valor(&f, Accion::PantallaCompleta), "Sí");
        assert_eq!(valor(&f, Accion::Sonido), "100 %");
        assert_eq!(valor(&f, Accion::Estadisticas), "No");
        d.grabando = None;
        d.clips = false;
        d.mando = EstadoMando::Esperando;
        d.silencio = true;
        let f = filas(&d);
        assert_eq!(valor(&f, Accion::Clip), "OBS apagado");
        assert_eq!(valor(&f, Accion::Grabar), "…");
        assert_eq!(valor(&f, Accion::Mando), "Pulsa un botón");
        assert_eq!(valor(&f, Accion::Sonido), "Silenciado");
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
}
