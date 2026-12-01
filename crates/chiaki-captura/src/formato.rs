// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Lógica pura de la capturadora: qué modo de video pedir y cómo pasar YUV a RGB.

use chiaki_i18n::t;

use crate::hdr::Curva;

/// Formato de píxel que entrega la capturadora.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sub {
    /// 4:2:2 empaquetado (Y0 U Y1 V). Sin comprimir: lo mejor del MS2130.
    Yuy2,
    /// 4:2:0 planar (plano Y + plano UV intercalado).
    Nv12,
    /// JPEG por fotograma: hay que decodificarlo (más latencia y CPU).
    Mjpg,
    /// Extra: 4:2:0 planar de 10 bits (como NV12, en palabras de 16 bits con el valor arriba).
    P010,
    /// Extra: 4:2:2 empaquetado de 10 bits (como YUY2, en palabras de 16 bits con el valor
    /// arriba).
    Y210,
    Otro,
}

impl Sub {
    /// Preferencia: sin comprimir primero. Extra: los de 10 bits van primero solo si se
    /// pidieron (HDR de la capturadora); si no, después de los de 8 (piden el doble de USB).
    fn rango(self, diez: bool) -> u8 {
        match (self, diez) {
            (Sub::Y210, true) => 7,
            (Sub::P010, true) => 6,
            (Sub::Yuy2, _) => 5,
            (Sub::Nv12, _) => 4,
            (Sub::Y210, false) => 3,
            (Sub::P010, false) => 2,
            (Sub::Mjpg, _) => 1,
            (Sub::Otro, _) => 0,
        }
    }

    /// Extra: ¿10 bits por muestra (en palabras de 16)?
    pub fn diez_bits(self) -> bool {
        matches!(self, Sub::P010 | Sub::Y210)
    }

    /// Bytes de una fila del primer plano (NV12: 1 por píxel; YUY2 y P010: 2; Y210: 4).
    pub fn bytes_fila(self, ancho: usize) -> usize {
        match self {
            Sub::Nv12 => ancho,
            Sub::Y210 => ancho * 4,
            _ => ancho * 2,
        }
    }

    /// Filas de todos los planos: los 4:2:0 llevan medio plano de croma debajo de la luma.
    pub fn filas(self, alto: usize) -> usize {
        match self {
            Sub::Nv12 | Sub::P010 => alto + alto / 2,
            _ => alto,
        }
    }

    /// Dónde está la luma en 8 bits de cada píxel: (primer byte, bytes de un píxel al
    /// siguiente). En 10 bits, el byte alto de la palabra.
    pub fn luma8(self) -> (usize, usize) {
        match self {
            Sub::Yuy2 => (0, 2),
            Sub::P010 => (1, 2),
            Sub::Y210 => (1, 4),
            _ => (0, 1),
        }
    }

    pub fn nombre(self) -> &'static str {
        match self {
            Sub::Yuy2 => "YUY2",
            Sub::Nv12 => "NV12",
            Sub::Mjpg => "MJPG",
            Sub::P010 => "P010",
            Sub::Y210 => "Y210",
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
    elegir_con(modos, monitor_px, false)
}

/// Extra: como [`elegir_para`]; con `diez` (HDR de 10 bits pedido), a igual resolución y fps,
/// P010/Y210 antes que los de 8 bits.
pub fn elegir_con(modos: &[Modo], monitor_px: u64, diez: bool) -> Option<Modo> {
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
                m.sub.rango(diez),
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
    matriz_de(coeficientes(m), r, false)
}

/// Extra: la matriz para lo que llega: en 10 bits (P010/Y210) cambian los niveles, y con señal
/// HDR (PQ o HLG) los coeficientes son los de BT.2020 (F2 sigue eligiendo el rango).
pub fn yuv_a_rgb_para(m: Matriz, r: Rango, sub: Sub, curva: Curva) -> [[f32; 4]; 3] {
    let k = if curva.es_hdr() {
        (0.2627, 0.0593)
    } else {
        coeficientes(m)
    };
    matriz_de(k, r, sub.diez_bits())
}

/// (Kr, Kb) de la norma.
fn coeficientes(m: Matriz) -> (f64, f64) {
    match m {
        Matriz::Bt709 => (0.2126, 0.0722),
        Matriz::Bt601 => (0.299, 0.114),
    }
}

/// El valor de la señal cuando la textura da 1,0: en 8 bits, 255; en 10 bits, 65535/64 (el
/// valor va en los 10 bits de arriba de la palabra de 16).
const TOPE_10: f64 = 65535.0 / 64.0;

fn matriz_de((kr, kb): (f64, f64), r: Rango, diez: bool) -> [[f32; 4]; 3] {
    let kg = 1.0 - kr - kb;
    // Y' = ys·Y + yo ; C' = cs·C + co (C' en −0.5..0.5)
    let (ys, yo, cs, co) = match (r, diez) {
        (Rango::Limitado, false) => (255.0 / 219.0, -16.0 / 219.0, 255.0 / 224.0, -128.0 / 224.0),
        (Rango::Completo, false) => (1.0, 0.0, 1.0, -128.0 / 255.0),
        // Extra: 10 bits: luma 64–940 y croma 64–960 (centro 512), o 0–1023.
        (Rango::Limitado, true) => (TOPE_10 / 876.0, -64.0 / 876.0, TOPE_10 / 896.0, -512.0 / 896.0),
        (Rango::Completo, true) => (TOPE_10 / 1023.0, 0.0, TOPE_10 / 1023.0, -512.0 / 1023.0),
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

/// Extra: como [`convertir`], con muestras de 16 bits (P010/Y210, el valor de 10 bits arriba).
pub fn convertir16(mat: &[[f32; 4]; 3], y: u16, cb: u16, cr: u16) -> [f32; 3] {
    let v = [
        f32::from(y) / 65535.0,
        f32::from(cb) / 65535.0,
        f32::from(cr) / 65535.0,
        1.0,
    ];
    mat.map(|f| (f[0] * v[0] + f[1] * v[1] + f[2] * v[2] + f[3] * v[3]).clamp(0.0, 1.0))
}

/// El fotograma es (casi) negro: Y máxima de una muestra dispersa por debajo del negro + margen.
/// Con HDCP activo en la PS5, las capturadoras entregan negro en vez de imagen.
pub fn casi_negro(datos: &[u8], sub: Sub, ancho: usize, alto: usize, stride: usize) -> bool {
    let paso = 16;
    let mut max = 0u8;
    // En 10 bits se mira el byte alto de cada palabra (la luma en 8 bits).
    let (desde, bytes) = sub.luma8();
    for fila in (0..alto).step_by(paso) {
        let base = fila * stride + desde;
        for col in (0..ancho).step_by(paso) {
            let i = base + col * bytes;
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
    fn diez_bits_solo_si_se_piden() {
        let modos = [
            m(Sub::Yuy2, 1920, 1080, 60),
            m(Sub::P010, 1920, 1080, 60),
            m(Sub::Y210, 1920, 1080, 30),
        ];
        assert_eq!(elegir(&modos), Some(m(Sub::Yuy2, 1920, 1080, 60)));
        assert_eq!(
            elegir_con(&modos, TOPE_PIXELES, true),
            Some(m(Sub::P010, 1920, 1080, 60))
        );
        // Más fps sigue ganando al formato.
        let modos = [m(Sub::Y210, 1920, 1080, 30), m(Sub::Nv12, 1920, 1080, 60)];
        assert_eq!(
            elegir_con(&modos, TOPE_PIXELES, true),
            Some(m(Sub::Nv12, 1920, 1080, 60))
        );
        // Sin otra cosa, sirven igual; y antes que MJPG.
        let modos = [m(Sub::Mjpg, 1920, 1080, 60), m(Sub::P010, 1920, 1080, 60)];
        assert_eq!(elegir(&modos), Some(m(Sub::P010, 1920, 1080, 60)));
    }

    #[test]
    fn niveles_de_10_bits_y_bt2020() {
        // Con 8 bits y SDR, la misma matriz de siempre.
        for (mt, r) in COLORES {
            assert_eq!(yuv_a_rgb_para(mt, r, Sub::Yuy2, Curva::Sdr), yuv_a_rgb(mt, r));
        }
        let mat = yuv_a_rgb_para(Matriz::Bt709, Rango::Limitado, Sub::P010, Curva::Pq);
        let p = |v: u16| v << 6;
        let blanco = convertir16(&mat, p(940), p(512), p(512));
        let negro = convertir16(&mat, p(64), p(512), p(512));
        assert!(cerca(blanco, [1.0; 3]), "{blanco:?}");
        assert!(cerca(negro, [0.0; 3]), "{negro:?}");
        // Rojo puro con los coeficientes de BT.2020: Y' = Kr, Cb' = −Kr/(2(1−Kb)), Cr' = ½.
        let (kr, kb) = (0.2627f32, 0.0593f32);
        let y = (64.0 + 876.0 * kr).round() as u16;
        let cb = (512.0 + 896.0 * (-kr / (2.0 * (1.0 - kb)))).round() as u16;
        let cr = (512.0 + 896.0 * 0.5f32).round() as u16;
        let rojo = convertir16(&mat, p(y), p(cb), p(cr));
        assert!(cerca(rojo, [1.0, 0.0, 0.0]), "{rojo:?}");
        // Rango completo en 10 bits.
        let mat = yuv_a_rgb_para(Matriz::Bt709, Rango::Completo, Sub::Y210, Curva::Sdr);
        assert!(cerca(convertir16(&mat, p(1023), p(512), p(512)), [1.0; 3]));
    }

    #[test]
    fn diez_bits_en_bytes() {
        assert_eq!((Sub::P010.bytes_fila(8), Sub::P010.filas(4)), (16, 6));
        assert_eq!((Sub::Y210.bytes_fila(8), Sub::Y210.filas(4)), (32, 4));
        assert_eq!((Sub::Nv12.bytes_fila(8), Sub::Yuy2.bytes_fila(8)), (8, 16));
        // Negro en 10 bits (luma 64 → byte alto 16) y gris claro.
        let (w, h) = (64usize, 32usize);
        let mut p010 = Vec::new();
        for _ in 0..w * h {
            p010.extend_from_slice(&(64u16 << 6).to_le_bytes());
        }
        assert!(casi_negro(&p010, Sub::P010, w, h, w * 2));
        p010[1] = 200;
        assert!(!casi_negro(&p010, Sub::P010, w, h, w * 2));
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
