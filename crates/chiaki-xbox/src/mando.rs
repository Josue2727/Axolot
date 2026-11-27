//! El mando en el canal `input` de la consola, con el formato de Greenlight
//! (`packages/player/src/client/lib/channel/input/packet.ts` y `channel/input.ts`, MIT).
//!
//! Cada paquete lleva una cabecera de 14 bytes (tipo de reporte `u16`, secuencia `u32` y tiempo
//! en ms `f64`, todo little-endian) y después las secciones que indica el tipo. Del mando se
//! manda un cuadro por paquete (sección `Gamepad`, 23 bytes); la consola contesta con reportes
//! de vibración por el mismo canal.

/// Botones del mando de Xbox (máscara `u16` del cuadro `Gamepad`).
pub mod boton {
    /// El botón Xbox (guía).
    pub const NEXUS: u16 = 1 << 1;
    pub const MENU: u16 = 1 << 2;
    pub const VIEW: u16 = 1 << 3;
    pub const A: u16 = 1 << 4;
    pub const B: u16 = 1 << 5;
    pub const X: u16 = 1 << 6;
    pub const Y: u16 = 1 << 7;
    pub const ARRIBA: u16 = 1 << 8;
    pub const ABAJO: u16 = 1 << 9;
    pub const IZQUIERDA: u16 = 1 << 10;
    pub const DERECHA: u16 = 1 << 11;
    pub const LB: u16 = 1 << 12;
    pub const RB: u16 = 1 << 13;
    /// Clic de la palanca izquierda.
    pub const L3: u16 = 1 << 14;
    /// Clic de la palanca derecha.
    pub const R3: u16 = 1 << 15;
}

/// Estado del mando como lo espera la consola: palancas con arriba y derecha positivos
/// (-32767 a 32767) y gatillos de 0 a 65535.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mando {
    pub botones: u16,
    pub izq_x: i16,
    pub izq_y: i16,
    pub der_x: i16,
    pub der_y: i16,
    pub gatillo_izq: u16,
    pub gatillo_der: u16,
}

/// Tipos de reporte (máscara de la cabecera).
const TIPO_MANDO: u16 = 2;
const TIPO_METADATOS_SERVIDOR: u8 = 16;
const TIPO_VIBRACION: u8 = 128;

/// Largo de un paquete con un solo cuadro del mando: cabecera, cantidad y cuadro.
pub const LARGO_PAQUETE: usize = 14 + 1 + 23;

/// Paquete `Gamepad` con un cuadro del mando `indice`.
pub fn paquete(secuencia: u32, ms: f64, indice: u8, m: &Mando) -> [u8; LARGO_PAQUETE] {
    let eje = |v: i16| v.max(-32767).to_le_bytes();
    let mut p = [0u8; LARGO_PAQUETE];
    p[0..2].copy_from_slice(&TIPO_MANDO.to_le_bytes());
    p[2..6].copy_from_slice(&secuencia.to_le_bytes());
    p[6..14].copy_from_slice(&ms.to_le_bytes());
    p[14] = 1;
    p[15] = indice;
    p[16..18].copy_from_slice(&m.botones.to_le_bytes());
    p[18..20].copy_from_slice(&eje(m.izq_x));
    p[20..22].copy_from_slice(&eje(m.izq_y));
    p[22..24].copy_from_slice(&eje(m.der_x));
    p[24..26].copy_from_slice(&eje(m.der_y));
    p[26..28].copy_from_slice(&m.gatillo_izq.to_le_bytes());
    p[28..30].copy_from_slice(&m.gatillo_der.to_le_bytes());
    // «PhysicalPhysicality» en little-endian y «VirtualPhysicality» en big-endian, como
    // Greenlight.
    p[30..34].copy_from_slice(&1u32.to_le_bytes());
    p[34..38].copy_from_slice(&1u32.to_be_bytes());
    p
}

/// Vibración que pide la consola. Los motores van de 0 a 100 (%).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Vibracion {
    pub indice: u8,
    pub izquierdo: u8,
    pub derecho: u8,
    pub gatillo_izq: u8,
    pub gatillo_der: u8,
    pub duracion_ms: u16,
    pub espera_ms: u16,
    pub repeticiones: u8,
}

/// Lo que manda la consola por el canal `input`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reporte {
    Vibracion(Vibracion),
    /// Tamaño del video de la consola.
    Pantalla {
        ancho: u32,
        alto: u32,
    },
}

/// Lee un reporte de la consola; `None` si es otro tipo o está incompleto.
pub fn leer_reporte(d: &[u8]) -> Option<Reporte> {
    match *d.first()? {
        TIPO_VIBRACION if d.len() >= 13 => Some(Reporte::Vibracion(Vibracion {
            indice: d[3],
            izquierdo: d[4].min(100),
            derecho: d[5].min(100),
            gatillo_izq: d[6].min(100),
            gatillo_der: d[7].min(100),
            duracion_ms: u16::from_le_bytes([d[8], d[9]]),
            espera_ms: u16::from_le_bytes([d[10], d[11]]),
            repeticiones: d[12],
        })),
        TIPO_METADATOS_SERVIDOR if d.len() >= 10 => Some(Reporte::Pantalla {
            alto: u32::from_le_bytes(d[2..6].try_into().ok()?),
            ancho: u32::from_le_bytes(d[6..10].try_into().ok()?),
        }),
        _ => None,
    }
}

/// De porcentaje (0–100) a la intensidad de 0 a 255 que usa la app.
pub fn intensidad(porcentaje: u8) -> u8 {
    (u16::from(porcentaje.min(100)) * 255 / 100) as u8
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn paquete_como_greenlight() {
        let m = Mando {
            botones: boton::A | boton::MENU,
            izq_x: 1000,
            izq_y: i16::MIN,
            der_x: -5,
            der_y: 32767,
            gatillo_izq: 65535,
            gatillo_der: 0,
        };
        let p = paquete(7, 1234.5, 0, &m);
        assert_eq!(p.len(), 38);
        assert_eq!(u16::from_le_bytes([p[0], p[1]]), 2);
        assert_eq!(u32::from_le_bytes(p[2..6].try_into().unwrap()), 7);
        assert_eq!(f64::from_le_bytes(p[6..14].try_into().unwrap()), 1234.5);
        assert_eq!((p[14], p[15]), (1, 0));
        assert_eq!(u16::from_le_bytes([p[16], p[17]]), 16 | 4);
        assert_eq!(i16::from_le_bytes([p[18], p[19]]), 1000);
        // Recortado a -32767, como `_normalizeAxisValue`.
        assert_eq!(i16::from_le_bytes([p[20], p[21]]), -32767);
        assert_eq!(i16::from_le_bytes([p[22], p[23]]), -5);
        assert_eq!(i16::from_le_bytes([p[24], p[25]]), 32767);
        assert_eq!(u16::from_le_bytes([p[26], p[27]]), 65535);
        assert_eq!(u16::from_le_bytes([p[28], p[29]]), 0);
        assert_eq!(&p[30..34], &[1, 0, 0, 0]);
        assert_eq!(&p[34..38], &[0, 0, 0, 1]);
    }

    #[test]
    fn lee_la_vibracion() {
        let d = [128, 0, 0, 0, 60, 150, 0, 10, 0xf4, 0x01, 0, 0, 2];
        assert_eq!(
            leer_reporte(&d),
            Some(Reporte::Vibracion(Vibracion {
                indice: 0,
                izquierdo: 60,
                derecho: 100,
                gatillo_izq: 0,
                gatillo_der: 10,
                duracion_ms: 500,
                espera_ms: 0,
                repeticiones: 2,
            }))
        );
        assert_eq!(leer_reporte(&d[..12]), None);
        assert_eq!(leer_reporte(&[]), None);
        assert_eq!(leer_reporte(&[2, 0, 0]), None);
    }

    #[test]
    fn lee_el_tamano_de_la_pantalla() {
        let mut d = vec![16, 0];
        d.extend(1080u32.to_le_bytes());
        d.extend(1920u32.to_le_bytes());
        assert_eq!(
            leer_reporte(&d),
            Some(Reporte::Pantalla {
                ancho: 1920,
                alto: 1080
            })
        );
    }

    #[test]
    fn intensidades() {
        assert_eq!(intensidad(0), 0);
        assert_eq!(intensidad(50), 127);
        assert_eq!(intensidad(100), 255);
        assert_eq!(intensidad(250), 255);
    }
}
