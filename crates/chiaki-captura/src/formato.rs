// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Lógica pura de la capturadora: qué modo de video pedir y cómo pasar YUV a RGB.

use chiaki_i18n::t;

/// Formato de píxel que entrega la capturadora.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sub {
    /// 4:2:2 empaquetado (Y0 U Y1 V). Sin comprimir: lo mejor del MS2130.
    Yuy2,
    /// 4:2:0 planar (plano Y + plano UV intercalado).
    Nv12,
    /// JPEG por fotograma: hay que decodificarlo (más latencia y CPU).
    Mjpg,
    Otro,
}

impl Sub {
    /// Preferencia: sin comprimir primero.
    fn rango(self) -> u8 {
        match self {
            Sub::Yuy2 => 3,
            Sub::Nv12 => 2,
            Sub::Mjpg => 1,
            Sub::Otro => 0,
        }
    }

    pub fn nombre(self) -> &'static str {
        match self {
            Sub::Yuy2 => "YUY2",
            Sub::Nv12 => "NV12",
            Sub::Mjpg => "MJPG",
            Sub::Otro => "?",
        }
    }
}

/// Un modo nativo que ofrece la capturadora.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Modo {
    /// Índice del tipo nativo en Media Foundation.
    pub indice: u32,
    pub sub: Sub,
    pub ancho: u32,
    pub alto: u32,
    pub fps_num: u32,
    pub fps_den: u32,
}

impl Modo {
    pub fn fps(&self) -> f64 {
        if self.fps_den == 0 {
            0.0
        } else {
            f64::from(self.fps_num) / f64::from(self.fps_den)
        }
    }

    pub fn describir(&self) -> String {
        t!(
            "capture.modo.describir",
            ancho = self.ancho,
            alto = self.alto,
            fps = format!("{:.0}", self.fps()),
            formato = self.sub.nombre()
        )
    }
}

/// Consejo si el modo elegido no es el ideal. En USB 2 el MS2130 solo da 1080p60 comprimido
/// (MJPG: un fotograma más de retraso y peor imagen) o baja la resolución/fps.
pub fn consejo(m: &Modo) -> Option<&'static str> {
    let px = u64::from(m.ancho) * u64::from(m.alto);
    if m.sub == Sub::Mjpg {
        Some(t!("capture.modo.mjpg"))
    } else if px < TOPE_PIXELES || m.fps().round() < 50.0 {
        Some(t!("capture.modo.lento"))
    } else {
        None
    }
}

/// Píxeles de 1080p: más resolución no sirve en un monitor 1080p y le quita fps a la captura.
const TOPE_PIXELES: u64 = 1920 * 1080;

/// Elige el modo para jugar: la mayor resolución hasta 1080p, luego más fps, luego el formato
/// sin comprimir y, a igualdad, el de menos píxeles reales (4K30 no le gana a 1080p30).
pub fn elegir(modos: &[Modo]) -> Option<Modo> {
    elegir_para(modos, TOPE_PIXELES)
}

/// Extra: como [`elegir`], sabiendo los píxeles del monitor más grande. Con un monitor de más
/// de 1080p (1440p, 4K) se prefiere más resolución, pero solo a igual fps y con el mismo tipo
/// de formato (sin comprimir antes que MJPEG): 1440p60 sin comprimir le gana a 1080p60, y
/// 4K30 nunca a 1080p60.
pub fn elegir_para(modos: &[Modo], monitor_px: u64) -> Option<Modo> {
    let tope = monitor_px.max(TOPE_PIXELES);
    modos
        .iter()
        .filter(|m| m.sub != Sub::Otro && m.ancho > 0 && m.alto > 0)
        .max_by_key(|m| {
            let px = u64::from(m.ancho) * u64::from(m.alto);
            // fps redondeado a 1: 59.94 y 60 empatan y decide el formato.
            let fps = m.fps().round() as u64;
            (
                px.min(TOPE_PIXELES),
                fps,
                m.sub.rango(),
                px.min(tope),
                std::cmp::Reverse(px),
            )
        })
        .copied()
}

/// Coeficientes de luma de la norma.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Matriz {
    Bt709,
    Bt601,
}

/// Rango de la señal YUV.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rango {
    /// 16–235 (lo normal en video).
    Limitado,
    /// 0–255.
    Completo,
}

/// Combinaciones en el orden en que F2 las recorre.
pub const COLORES: [(Matriz, Rango); 4] = [
    (Matriz::Bt709, Rango::Limitado),
    (Matriz::Bt601, Rango::Limitado),
    (Matriz::Bt709, Rango::Completo),
    (Matriz::Bt601, Rango::Completo),
];

pub fn nombre_color(m: Matriz, r: Rango) -> &'static str {
    match (m, r) {
        (Matriz::Bt709, Rango::Limitado) => t!("capture.colores.bt709_limitado"),
        (Matriz::Bt601, Rango::Limitado) => t!("capture.colores.bt601_limitado"),
        (Matriz::Bt709, Rango::Completo) => t!("capture.colores.bt709_completo"),
        (Matriz::Bt601, Rango::Completo) => t!("capture.colores.bt601_completo"),
    }
}

/// Matriz 3×4 que el shader aplica a (Y, Cb, Cr, 1), con los valores tal como salen de la
/// textura (0..1). Cada fila da R, G o B.
pub fn yuv_a_rgb(m: Matriz, r: Rango) -> [[f32; 4]; 3] {
    let (kr, kb) = match m {
        Matriz::Bt709 => (0.2126f64, 0.0722f64),
        Matriz::Bt601 => (0.299, 0.114),
    };
    let kg = 1.0 - kr - kb;
    // Y' = ys·Y + yo ; C' = cs·C + co (C' en −0.5..0.5)
    let (ys, yo, cs, co) = match r {
        Rango::Limitado => (255.0 / 219.0, -16.0 / 219.0, 255.0 / 224.0, -128.0 / 224.0),
        Rango::Completo => (1.0, 0.0, 1.0, -128.0 / 255.0),
    };
    // R = Y' + a·Cr' ; G = Y' − b·Cb' − c·Cr' ; B = Y' + d·Cb'
    let a = 2.0 * (1.0 - kr);
    let b = 2.0 * kb * (1.0 - kb) / kg;
    let c = 2.0 * kr * (1.0 - kr) / kg;
    let d = 2.0 * (1.0 - kb);
    let fila = |cb: f64, cr: f64| {
        [
            ys as f32,
            (cb * cs) as f32,
            (cr * cs) as f32,
            (yo + (cb + cr) * co) as f32,
        ]
    };
    [fila(0.0, a), fila(-b, -c), fila(d, 0.0)]
}

/// Aplica la matriz a un píxel (Y, Cb, Cr en 0..255), recortando a 0..1. Es lo mismo que hace
/// el shader; sirve para las pruebas.
pub fn convertir(mat: &[[f32; 4]; 3], y: u8, cb: u8, cr: u8) -> [f32; 3] {
    let v = [
        f32::from(y) / 255.0,
        f32::from(cb) / 255.0,
        f32::from(cr) / 255.0,
        1.0,
    ];
    mat.map(|f| (f[0] * v[0] + f[1] * v[1] + f[2] * v[2] + f[3] * v[3]).clamp(0.0, 1.0))
}

/// El fotograma es (casi) negro: Y máxima de una muestra dispersa por debajo del negro + margen.
/// Con HDCP activo en la PS5, las capturadoras entregan negro en vez de imagen.
pub fn casi_negro(datos: &[u8], sub: Sub, ancho: usize, alto: usize, stride: usize) -> bool {
    let paso = 16;
    let mut max = 0u8;
    for fila in (0..alto).step_by(paso) {
        let base = fila * stride;
        for col in (0..ancho).step_by(paso) {
            let i = match sub {
                Sub::Yuy2 => base + col * 2,
                _ => base + col,
            };
            if let Some(&y) = datos.get(i) {
                max = max.max(y);
            }
        }
    }
    max <= 24
}

/// Rectángulo (x, y, ancho, alto) para mostrar `fuente` dentro de `destino` sin deformar.
pub fn encajar(fuente: (u32, u32), destino: (u32, u32)) -> (f32, f32, f32, f32) {
    let (fw, fh) = (fuente.0.max(1) as f32, fuente.1.max(1) as f32);
    let (dw, dh) = (destino.0.max(1) as f32, destino.1.max(1) as f32);
    let escala = (dw / fw).min(dh / fh);
    let (w, h) = ((fw * escala).round(), (fh * escala).round());
    (((dw - w) / 2.0).floor(), ((dh - h) / 2.0).floor(), w, h)
}

/// Extra: como [`encajar`], pero el video crece solo en múltiplos enteros (1×, 2×, 3×…) para
/// que cada píxel quede nítido. Si ni a 1× cabe, se achica como siempre.
pub fn encajar_entero(fuente: (u32, u32), destino: (u32, u32)) -> (f32, f32, f32, f32) {
    let (fw, fh) = (fuente.0.max(1), fuente.1.max(1));
    let (dw, dh) = (destino.0.max(1), destino.1.max(1));
    let veces = (dw / fw).min(dh / fh);
    if veces == 0 {
        return encajar(fuente, destino);
    }
    let (w, h) = (fw * veces, fh * veces);
    (
        ((dw - w) / 2) as f32,
        ((dh - h) / 2) as f32,
        w as f32,
        h as f32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escalado_entero() {
        // 1080p en una ventana de 1440p: a 1×, centrado.
        assert_eq!(
            encajar_entero((1920, 1080), (2560, 1440)),
            (320.0, 180.0, 1920.0, 1080.0)
        );
        // 1080p en 4K: justo 2×.
        assert_eq!(
            encajar_entero((1920, 1080), (3840, 2160)),
            (0.0, 0.0, 3840.0, 2160.0)
        );
        // 720p en 4K: 3×.
        assert_eq!(
            encajar_entero((1280, 720), (3840, 2160)),
            (0.0, 0.0, 3840.0, 2160.0)
        );
        // Ventana más chica que el video: se achica como siempre.
        assert_eq!(
            encajar_entero((1920, 1080), (960, 540)),
            encajar((1920, 1080), (960, 540))
        );
    }

    #[test]
    fn aconseja_usb3_si_el_modo_es_pobre() {
        let m = |sub, ancho, alto, fps_num| Modo {
            indice: 0,
            sub,
            ancho,
            alto,
            fps_num,
            fps_den: 1,
        };
        assert_eq!(consejo(&m(Sub::Yuy2, 1920, 1080, 60)), None);
        assert_eq!(consejo(&m(Sub::Nv12, 1920, 1080, 60)), None);
        assert_eq!(
            consejo(&m(Sub::Mjpg, 1920, 1080, 60)),
            Some(t!("capture.modo.mjpg"))
        );
        assert_eq!(
            consejo(&m(Sub::Yuy2, 1280, 720, 60)),
            Some(t!("capture.modo.lento"))
        );
        assert_eq!(
            consejo(&m(Sub::Yuy2, 1920, 1080, 30)),
            Some(t!("capture.modo.lento"))
        );
        // 59.94 cuenta como 60.
        let ntsc = Modo {
            fps_num: 60000,
            fps_den: 1001,
            ..m(Sub::Yuy2, 1920, 1080, 0)
        };
        assert_eq!(consejo(&ntsc), None);
    }

    fn m(sub: Sub, ancho: u32, alto: u32, fps: u32) -> Modo {
        Modo {
            indice: 0,
            sub,
            ancho,
            alto,
            fps_num: fps,
            fps_den: 1,
        }
    }

    #[test]
    fn elige_1080p60_sin_comprimir() {
        // Lo que anuncia un MS2130 típico.
        let modos = [
            m(Sub::Mjpg, 3840, 2160, 30),
            m(Sub::Mjpg, 1920, 1080, 60),
            m(Sub::Yuy2, 1920, 1080, 60),
            m(Sub::Yuy2, 2560, 1440, 30),
            m(Sub::Nv12, 1920, 1080, 60),
            m(Sub::Yuy2, 1280, 720, 60),
        ];
        assert_eq!(elegir(&modos), Some(m(Sub::Yuy2, 1920, 1080, 60)));
    }

    #[test]
    fn mas_fps_gana_al_formato() {
        let modos = [m(Sub::Yuy2, 1920, 1080, 30), m(Sub::Mjpg, 1920, 1080, 60)];
        assert_eq!(elegir(&modos), Some(m(Sub::Mjpg, 1920, 1080, 60)));
        // 59.94 empata con 60 y gana el sin comprimir.
        let ntsc = Modo {
            fps_num: 60000,
            fps_den: 1001,
            ..m(Sub::Yuy2, 1920, 1080, 0)
        };
        assert_eq!(elegir(&[m(Sub::Mjpg, 1920, 1080, 60), ntsc]), Some(ntsc));
        // 4K30 no gana a 1080p30 a igualdad.
        assert_eq!(
            elegir(&[m(Sub::Mjpg, 3840, 2160, 30), m(Sub::Mjpg, 1920, 1080, 30)]),
            Some(m(Sub::Mjpg, 1920, 1080, 30))
        );
        assert_eq!(elegir(&[m(Sub::Otro, 1920, 1080, 60)]), None);
    }

    #[test]
    fn con_un_monitor_4k_mas_resolucion_solo_a_igual_fps() {
        let cuatro_k = 3840 * 2160;
        // Lo de siempre con un monitor 1080p.
        let modos = [
            m(Sub::Yuy2, 1920, 1080, 60),
            m(Sub::Yuy2, 2560, 1440, 60),
            m(Sub::Mjpg, 3840, 2160, 30),
        ];
        assert_eq!(
            elegir_para(&modos, 1920 * 1080),
            Some(m(Sub::Yuy2, 1920, 1080, 60))
        );
        // Con un 4K: 1440p60 sin comprimir le gana a 1080p60; el 4K30 no.
        assert_eq!(
            elegir_para(&modos, cuatro_k),
            Some(m(Sub::Yuy2, 2560, 1440, 60))
        );
        // Más resolución pero comprimida (MJPEG): sigue ganando la sin comprimir.
        let modos = [m(Sub::Yuy2, 1920, 1080, 60), m(Sub::Mjpg, 2560, 1440, 60)];
        assert_eq!(
            elegir_para(&modos, cuatro_k),
            Some(m(Sub::Yuy2, 1920, 1080, 60))
        );
        // Nunca más que el monitor: 4K60 en un monitor 1440p no le gana a 1440p60.
        let modos = [m(Sub::Nv12, 2560, 1440, 60), m(Sub::Nv12, 3840, 2160, 60)];
        assert_eq!(
            elegir_para(&modos, 2560 * 1440),
            Some(m(Sub::Nv12, 2560, 1440, 60))
        );
    }

    fn cerca(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.02)
    }

    #[test]
    fn colores_conocidos() {
        let lim = yuv_a_rgb(Matriz::Bt709, Rango::Limitado);
        assert!(cerca(convertir(&lim, 16, 128, 128), [0.0, 0.0, 0.0]));
        assert!(cerca(convertir(&lim, 235, 128, 128), [1.0, 1.0, 1.0]));
        // Rojo puro BT.709 limitado: Y=63 Cb=102 Cr=240.
        assert!(cerca(convertir(&lim, 63, 102, 240), [1.0, 0.0, 0.0]));
        // Verde puro BT.709: Y=173 Cb=42 Cr=26.
        assert!(cerca(convertir(&lim, 173, 42, 26), [0.0, 1.0, 0.0]));
        // Rojo puro BT.601 limitado: Y=81 Cb=90 Cr=240.
        let l601 = yuv_a_rgb(Matriz::Bt601, Rango::Limitado);
        assert!(cerca(convertir(&l601, 81, 90, 240), [1.0, 0.0, 0.0]));
        let full = yuv_a_rgb(Matriz::Bt709, Rango::Completo);
        assert!(cerca(convertir(&full, 0, 128, 128), [0.0, 0.0, 0.0]));
        assert!(cerca(convertir(&full, 255, 128, 128), [1.0, 1.0, 1.0]));
    }

    #[test]
    fn detecta_negro() {
        let (w, h) = (64usize, 32usize);
        let mut yuy2 = vec![128u8; w * 2 * h];
        for p in yuy2.as_chunks_mut::<2>().0 {
            p[0] = 16;
        }
        assert!(casi_negro(&yuy2, Sub::Yuy2, w, h, w * 2));
        yuy2[16 * w * 2 + 32 * 2] = 200; // un punto de HUD en la muestra
        assert!(!casi_negro(&yuy2, Sub::Yuy2, w, h, w * 2));
    }

    #[test]
    fn encaja_sin_deformar() {
        assert_eq!(
            encajar((1920, 1080), (1920, 1080)),
            (0.0, 0.0, 1920.0, 1080.0)
        );
        assert_eq!(
            encajar((1920, 1080), (1920, 1200)),
            (0.0, 60.0, 1920.0, 1080.0)
        );
        assert_eq!(
            encajar((1920, 1080), (2560, 1080)),
            (320.0, 0.0, 1920.0, 1080.0)
        );
    }
}
