// SPDX-License-Identifier: LicenseRef-AGPL-3.0-only
//! Captura de pantalla (F12, menú o Select + LB): el fotograma tal como llega por HDMI, sin
//! menú ni avisos. Se guarda en PNG en `Imágenes\PS5` y se copia al portapapeles para pegarla
//! en Discord con Ctrl+V. Extra: con otra consola elegida para la capturadora, en su carpeta y
//! con su nombre (`Imágenes\Xbox\Xbox …png`; ver `Fuente::etiqueta_archivos`); las de antes
//! se quedan donde estaban.

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{GENERIC_WRITE, GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatJpeg, GUID_ContainerFormatPng,
    GUID_WICPixelFormat24bppBGR, IWICImagingFactory, WICBitmapEncoderNoCache,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Shell::{FOLDERID_Pictures, KNOWN_FOLDER_FLAG, SHGetKnownFolderPath};
use windows::core::{HSTRING, w};

use chiaki_i18n::t;

use super::formato::{self, Sub};
use super::opciones::Formato;

/// Formato de portapapeles «mapa de bits independiente del dispositivo» (`CF_DIB`).
const CF_DIB: u32 = 8;

/// Copia del fotograma para convertirla fuera del bucle del visor.
pub struct Copia {
    pub datos: Vec<u8>,
    pub sub: Sub,
    pub ancho: u32,
    pub alto: u32,
    /// Extra: la curva con la que se lee (HDR de la capturadora): con HDR se adapta a SDR.
    pub curva: crate::hdr::Curva,
}

/// Imagen BGR de 24 bits, filas de arriba abajo de `paso` bytes (múltiplo de 4, como un DIB).
pub struct Bgr {
    pub ancho: u32,
    pub alto: u32,
    pub paso: usize,
    pub px: Vec<u8>,
}

/// Resultado de una captura.
pub struct Hecha {
    pub ruta: PathBuf,
    /// ¿Quedó también en el portapapeles?
    pub copiada: bool,
}

/// YUY2/NV12 → BGR con la misma matriz de color que usa la pantalla. `None` si el fotograma
/// no tiene datos suficientes o es de un formato sin convertir. Extra: también P010/Y210, y con
/// señal HDR los tonos se adaptan a SDR como en la pantalla con un monitor SDR (PNG y JPG son
/// SDR).
pub fn a_bgr(c: &Copia, mat: &[[f32; 4]; 3]) -> Option<Bgr> {
    let (w, h) = (c.ancho as usize, c.alto as usize);
    if w < 2 || h < 2 {
        return None;
    }
    let paso = (w * 3).div_ceil(4) * 4;
    let mut px = vec![0u8; paso * h];
    let a_byte = |v: f32| (v * 255.0 + 0.5) as u8;
    let curva = c.curva;
    let mut poner = |x: usize, y: usize, rgb: [f32; 3]| {
        let rgb = crate::hdr::a_sdr(rgb, curva);
        let i = y * paso + x * 3;
        px[i] = a_byte(rgb[2]);
        px[i + 1] = a_byte(rgb[1]);
        px[i + 2] = a_byte(rgb[0]);
    };
    match c.sub {
        Sub::Yuy2 => {
            let fila = w * 2;
            if c.datos.len() < fila * h {
                return None;
            }
            for y in 0..h {
                let f = &c.datos[y * fila..(y + 1) * fila];
                for (par, &[y0, u, y1, v]) in f.as_chunks::<4>().0.iter().enumerate() {
                    poner(par * 2, y, formato::convertir(mat, y0, u, v));
                    poner(par * 2 + 1, y, formato::convertir(mat, y1, u, v));
                }
            }
        }
        Sub::Nv12 => {
            if c.datos.len() < w * h + w * h.div_ceil(2) {
                return None;
            }
            let (luma, croma) = c.datos.split_at(w * h);
            for y in 0..h {
                for x in 0..w {
                    let uv = (y / 2) * w + (x / 2) * 2;
                    let rgb = formato::convertir(mat, luma[y * w + x], croma[uv], croma[uv + 1]);
                    poner(x, y, rgb);
                }
            }
        }
        // Extra: 10 bits en palabras de 16 (el valor arriba): como NV12 y YUY2.
        Sub::P010 => {
            let fila = w * 2;
            if c.datos.len() < fila * h + fila * h.div_ceil(2) {
                return None;
            }
            let (luma, croma) = c.datos.split_at(fila * h);
            let palabra = |d: &[u8], i: usize| u16::from_le_bytes([d[i], d[i + 1]]);
            for y in 0..h {
                for x in 0..w {
                    let uv = (y / 2) * fila + (x / 2) * 4;
                    let rgb = formato::convertir16(
                        mat,
                        palabra(luma, y * fila + x * 2),
                        palabra(croma, uv),
                        palabra(croma, uv + 2),
                    );
                    poner(x, y, rgb);
                }
            }
        }
        Sub::Y210 => {
            let fila = w * 4;
            if c.datos.len() < fila * h {
                return None;
            }
            for y in 0..h {
                let f = &c.datos[y * fila..(y + 1) * fila];
                for (par, p) in f.as_chunks::<8>().0.iter().enumerate() {
                    let v = |i: usize| u16::from_le_bytes([p[i], p[i + 1]]);
                    poner(par * 2, y, formato::convertir16(mat, v(0), v(2), v(6)));
                    poner(par * 2 + 1, y, formato::convertir16(mat, v(4), v(2), v(6)));
                }
            }
        }
        // El MJPG lo decodifica Media Foundation a YUY2 antes de llegar aquí.
        Sub::Mjpg | Sub::Otro => return None,
    }
    Some(Bgr {
        ancho: c.ancho,
        alto: c.alto,
        paso,
        px,
    })
}

/// Nombre del archivo para una hora local dada: `PS5 2026-11-23 18-50-12.png`.
pub fn nombre(anio: u16, mes: u16, dia: u16, h: u16, m: u16, s: u16) -> String {
    nombre_con("PS5", (anio, mes, dia, h, m, s), Formato::Png)
}

/// Extra: igual que [`nombre`], con la consola (`Xbox 2026-…`) y la extensión del formato
/// elegido.
pub fn nombre_con(consola: &str, fecha: (u16, u16, u16, u16, u16, u16), f: Formato) -> String {
    let (anio, mes, dia, h, m, s) = fecha;
    format!(
        "{consola} {anio:04}-{mes:02}-{dia:02} {h:02}-{m:02}-{s:02}.{}",
        f.extension()
    )
}

/// Ruta libre en la carpeta: si ya existe (dos capturas en el mismo segundo), « (2)», « (3)»…
pub fn ruta_libre(carpeta: &Path, nombre: &str) -> PathBuf {
    let r = carpeta.join(nombre);
    if !r.exists() {
        return r;
    }
    let (base, ext) = nombre.rsplit_once('.').unwrap_or((nombre, "png"));
    (2..)
        .map(|n| carpeta.join(format!("{base} ({n}).{ext}")))
        .find(|r| !r.exists())
        .unwrap_or(r)
}

/// `Imágenes\PS5` del usuario (respeta si movió «Imágenes» a otro disco). Extra: o la de la
/// consola que llega por la capturadora (`consola`, ver `Fuente::etiqueta_archivos`).
pub fn carpeta(consola: &str) -> Option<PathBuf> {
    // SAFETY: la cadena la reserva el shell y se libera con CoTaskMemFree tras copiarla.
    let base = unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Pictures, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s?
    };
    Some(PathBuf::from(base).join(consola))
}

/// Guarda la imagen en PNG con WIC (el codificador de Windows; sin dependencias nuevas).
pub fn guardar_png(ruta: &Path, img: &Bgr) -> windows::core::Result<()> {
    guardar(ruta, img, Formato::Png)
}

/// Extra: guarda en PNG o JPG (calidad por defecto de WIC) según el formato elegido.
pub fn guardar(ruta: &Path, img: &Bgr, formato: Formato) -> windows::core::Result<()> {
    let contenedor = match formato {
        Formato::Png => GUID_ContainerFormatPng,
        Formato::Jpg => GUID_ContainerFormatJpeg,
    };
    // SAFETY: objetos COM creados aquí; WritePixels lee `alto` filas de `paso` bytes del búfer,
    // que mide exactamente eso.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let f: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let s = f.CreateStream()?;
        s.InitializeFromFilename(&HSTRING::from(ruta.as_os_str()), GENERIC_WRITE.0)?;
        let e = f.CreateEncoder(&contenedor, std::ptr::null())?;
        e.Initialize(&s, WICBitmapEncoderNoCache)?;
        let mut cuadro = None;
        let mut opciones = None;
        e.CreateNewFrame(&mut cuadro, &mut opciones)?;
        let cuadro = cuadro.ok_or_else(windows::core::Error::empty)?;
        cuadro.Initialize(opciones.as_ref())?;
        cuadro.SetSize(img.ancho, img.alto)?;
        let mut formato = GUID_WICPixelFormat24bppBGR;
        cuadro.SetPixelFormat(&mut formato)?;
        cuadro.WritePixels(img.alto, img.paso as u32, &img.px)?;
        cuadro.Commit()?;
        e.Commit()
    }
}

/// Bytes de un `CF_DIB`: cabecera BITMAPINFOHEADER + filas de abajo arriba.
pub fn dib(img: &Bgr) -> Vec<u8> {
    let mut v = Vec::with_capacity(40 + img.px.len());
    v.extend(40u32.to_le_bytes());
    v.extend((img.ancho as i32).to_le_bytes());
    // Alto positivo = filas de abajo arriba (lo que esperan todas las apps).
    v.extend((img.alto as i32).to_le_bytes());
    v.extend(1u16.to_le_bytes());
    v.extend(24u16.to_le_bytes());
    v.extend(0u32.to_le_bytes()); // BI_RGB
    v.extend((img.px.len() as u32).to_le_bytes());
    v.extend([0u8; 16]);
    for fila in img.px.chunks_exact(img.paso).rev() {
        v.extend_from_slice(fila);
    }
    v
}

/// Pone un bloque de bytes en el portapapeles con ese formato (ya abierto).
///
/// # Safety
/// El portapapeles debe estar abierto por este hilo.
unsafe fn poner(formato: u32, datos: &[u8]) -> windows::core::Result<()> {
    // SAFETY: memoria móvil propia; si SetClipboardData falla se libera aquí, si no pasa a ser
    // del sistema.
    unsafe {
        let h: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, datos.len())?;
        let p = GlobalLock(h);
        if p.is_null() {
            let _ = GlobalFree(Some(h));
            return Err(windows::core::Error::from_thread());
        }
        std::ptr::copy_nonoverlapping(datos.as_ptr(), p.cast::<u8>(), datos.len());
        let _ = GlobalUnlock(h);
        if let Err(e) = SetClipboardData(formato, Some(HANDLE(h.0))) {
            let _ = GlobalFree(Some(h));
            return Err(e);
        }
    }
    Ok(())
}

/// Copia la captura al portapapeles como imagen (DIB) y como PNG (Discord/Chrome prefieren
/// el PNG). `ventana` = HWND del visor (dueño del portapapeles).
pub fn copiar(ventana: isize, img: &Bgr, png: &[u8]) -> windows::core::Result<()> {
    let hwnd = HWND(ventana as *mut core::ffi::c_void);
    // SAFETY: abrir/vaciar/cerrar emparejados; `poner` se llama con el portapapeles abierto.
    unsafe {
        // Otra app puede tenerlo abierto un instante: reintentar.
        let mut abierto = OpenClipboard(Some(hwnd));
        for _ in 0..10 {
            if abierto.is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
            abierto = OpenClipboard(Some(hwnd));
        }
        abierto?;
        let r = (|| {
            EmptyClipboard()?;
            poner(CF_DIB, &dib(img))?;
            let png_id = RegisterClipboardFormatW(w!("PNG"));
            if png_id != 0 {
                poner(png_id, png)?;
            }
            Ok(())
        })();
        let _ = CloseClipboard();
        r
    }
}

/// Todo el proceso (en un hilo aparte): convertir, guardar y copiar. `consola`: la carpeta y
/// el comienzo del nombre (`PS5`, `Xbox`…).
pub fn hacer(
    c: Copia,
    mat: [[f32; 4]; 3],
    ventana: isize,
    formato: Formato,
    consola: &str,
) -> Result<Hecha, String> {
    let img = a_bgr(&c, &mat).ok_or(t!("capture.foto.sin_imagen"))?;
    let carpeta = carpeta(consola).ok_or(t!("capture.foto.sin_carpeta"))?;
    std::fs::create_dir_all(&carpeta).map_err(|e| {
        t!(
            "capture.foto.crear_carpeta",
            carpeta = carpeta.display(),
            error = e
        )
    })?;
    // SAFETY: consulta de la hora local sin efectos.
    let t = unsafe { GetLocalTime() };
    let ruta = ruta_libre(
        &carpeta,
        &nombre_con(
            consola,
            (t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond),
            formato,
        ),
    );
    guardar(&ruta, &img, formato)
        .map_err(|e| t!("capture.foto.guardar_png", error = e.message()))?;
    // Al portapapeles va siempre en PNG (Discord y Chrome lo prefieren): con JPG se arma una
    // copia PNG temporal.
    let png = match formato {
        Formato::Png => std::fs::read(&ruta),
        Formato::Jpg => png_temporal(&img),
    };
    let copiada = match png {
        Ok(png) => match copiar(ventana, &img, &png) {
            Ok(()) => true,
            Err(e) => {
                tracing::warn!("capture: could not copy the image to the clipboard: {e}");
                false
            }
        },
        Err(_) => false,
    };
    tracing::info!("capture: image saved to {}", ruta.display());
    Ok(Hecha { ruta, copiada })
}

/// Extra: la imagen achicada a `ancho` (promedio de cada bloque: sin dientes de sierra).
pub fn reducir(img: &Bgr, ancho: u32) -> Bgr {
    let (sw, sh) = (img.ancho as usize, img.alto as usize);
    if img.ancho <= ancho || sw == 0 || sh == 0 {
        return Bgr {
            ancho: img.ancho,
            alto: img.alto,
            paso: img.paso,
            px: img.px.clone(),
        };
    }
    let alto = ((u64::from(img.alto) * u64::from(ancho)) / u64::from(img.ancho)).max(1) as u32;
    let (w, h) = (ancho as usize, alto as usize);
    let paso = (w * 3).div_ceil(4) * 4;
    let mut px = vec![0u8; paso * h];
    for oy in 0..h {
        let y0 = oy * sh / h;
        let y1 = ((oy + 1) * sh / h).max(y0 + 1);
        for ox in 0..w {
            let x0 = ox * sw / w;
            let x1 = ((ox + 1) * sw / w).max(x0 + 1);
            let mut suma = [0u32; 3];
            for y in y0..y1 {
                let fila = &img.px[y * img.paso + x0 * 3..y * img.paso + x1 * 3];
                for p in fila.as_chunks::<3>().0 {
                    suma[0] += u32::from(p[0]);
                    suma[1] += u32::from(p[1]);
                    suma[2] += u32::from(p[2]);
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            let o = oy * paso + ox * 3;
            for (d, s) in px[o..o + 3].iter_mut().zip(suma) {
                *d = (s / n) as u8;
            }
        }
    }
    Bgr {
        ancho,
        alto,
        paso,
        px,
    }
}

/// Extra: brillo medio de la imagen (0–255).
pub fn brillo(img: &Bgr) -> f32 {
    let (w, h) = (img.ancho as usize, img.alto as usize);
    if w == 0 || h == 0 {
        return 0.0;
    }
    let suma: u64 = (0..h)
        .flat_map(|y| img.px[y * img.paso..y * img.paso + w * 3].iter())
        .map(|&b| u64::from(b))
        .sum();
    suma as f32 / (w * h * 3) as f32
}

/// Extra: más oscura que esto no sirve de portada (la consola en reposo, una pantalla negra).
const BRILLO_MINIMO: f32 = 14.0;

/// Extra: la foto de la portada de `id` en Inicio: un cuadro del juego achicado, en JPG (ver
/// `chiaki_plus::miniaturas::propia`). Casi negra no se guarda.
pub fn portada(c: Copia, mat: [[f32; 4]; 3], id: &str) -> Result<PathBuf, String> {
    use chiaki_plus::miniaturas;
    let img = a_bgr(&c, &mat).ok_or("the frame could not be converted")?;
    let chica = reducir(&img, miniaturas::Medida::Portada.ancho());
    if brillo(&chica) < BRILLO_MINIMO {
        return Err("the frame is almost black".into());
    }
    let carpeta = miniaturas::carpeta_propias();
    std::fs::create_dir_all(&carpeta).map_err(|e| e.to_string())?;
    let ruta = miniaturas::ruta_propia_nueva(&carpeta, id, chiaki_plus::sesiones::ahora());
    // Primero a un temporal: la app nunca ve una foto a medio escribir.
    let temporal = ruta.with_extension("tmp");
    guardar(&temporal, &chica, Formato::Jpg).map_err(|e| e.to_string())?;
    std::fs::rename(&temporal, &ruta).map_err(|e| e.to_string())?;
    miniaturas::limpiar_propias(&carpeta, id, 2);
    Ok(ruta)
}

/// Extra: cuándo sacar la foto de la portada: tras [`PORTADA_PRIMERA`] de imagen seguida (no
/// la pantalla de carga) y después cada [`PORTADA_CADA`] mientras se juega.
#[derive(Debug, Default)]
pub struct Portada {
    desde: Option<std::time::Instant>,
    ultima: Option<std::time::Instant>,
}

pub const PORTADA_PRIMERA: std::time::Duration = std::time::Duration::from_secs(20);
pub const PORTADA_CADA: std::time::Duration = std::time::Duration::from_secs(180);

impl Portada {
    /// ¿Toca sacarla ahora? `jugando`: hay imagen de la consola y no es negra.
    pub fn toca(&mut self, jugando: bool, ahora: std::time::Instant) -> bool {
        if !jugando {
            self.desde = None;
            return false;
        }
        let desde = *self.desde.get_or_insert(ahora);
        let toca = ahora.duration_since(desde) >= PORTADA_PRIMERA
            && self
                .ultima
                .is_none_or(|u| ahora.duration_since(u) >= PORTADA_CADA);
        if toca {
            self.ultima = Some(ahora);
        }
        toca
    }
}

/// Los bytes PNG de la imagen (pasando por un archivo temporal que se borra enseguida).
fn png_temporal(img: &Bgr) -> std::io::Result<Vec<u8>> {
    let ruta = std::env::temp_dir().join(format!("axolot-captura-{}.png", std::process::id()));
    guardar_png(&ruta, img).map_err(std::io::Error::other)?;
    let bytes = std::fs::read(&ruta);
    let _ = std::fs::remove_file(&ruta);
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formato::{Matriz, Rango, yuv_a_rgb};

    fn yuy2(w: u32, h: u32, y: u8, u: u8, v: u8) -> Copia {
        let mut datos = Vec::new();
        for _ in 0..(w * h / 2) {
            datos.extend([y, u, y, v]);
        }
        Copia {
            datos,
            sub: Sub::Yuy2,
            ancho: w,
            alto: h,
            curva: crate::hdr::Curva::Sdr,
        }
    }

    #[test]
    fn convierte_colores_y_alinea_filas() {
        let mat = yuv_a_rgb(Matriz::Bt709, Rango::Limitado);
        // Blanco y negro de rango limitado.
        let b = a_bgr(&yuy2(6, 2, 235, 128, 128), &mat).unwrap();
        assert_eq!(b.paso, 20, "6 px × 3 = 18 → 20 (múltiplo de 4)");
        assert_eq!(&b.px[..3], &[255, 255, 255]);
        let n = a_bgr(&yuy2(6, 2, 16, 128, 128), &mat).unwrap();
        assert_eq!(&n.px[..3], &[0, 0, 0]);
        // Rojo BT.709 limitado (Y 63, Cb 102, Cr 240): R alto, G y B bajos (en BGR).
        let r = a_bgr(&yuy2(2, 2, 63, 102, 240), &mat).unwrap();
        assert!(
            r.px[2] > 240 && r.px[1] < 20 && r.px[0] < 20,
            "{:?}",
            &r.px[..3]
        );
        // Datos cortos o formato sin convertir: nada.
        let mut corta = yuy2(4, 4, 16, 128, 128);
        corta.datos.truncate(10);
        assert!(a_bgr(&corta, &mat).is_none());
        let mut otro = yuy2(4, 4, 16, 128, 128);
        otro.sub = Sub::Otro;
        assert!(a_bgr(&otro, &mat).is_none());
    }

    #[test]
    fn nv12_usa_el_croma_de_cada_bloque() {
        let mat = yuv_a_rgb(Matriz::Bt709, Rango::Limitado);
        // 2×2: luma blanca, croma neutro.
        let c = Copia {
            datos: vec![235, 235, 235, 235, 128, 128],
            sub: Sub::Nv12,
            ancho: 2,
            alto: 2,
            curva: crate::hdr::Curva::Sdr,
        };
        let b = a_bgr(&c, &mat).unwrap();
        assert_eq!(b.paso, 8);
        for fila in b.px.chunks(b.paso) {
            assert_eq!(&fila[..6], &[255; 6]);
        }
    }

    /// Extra: HDR de la capturadora: un P010 HDR10 sale adaptado a SDR (el pico de la señal es
    /// blanco; la mitad del brillo, un gris), y Y210 igual.
    #[test]
    fn hdr_en_10_bits_se_adapta_a_sdr() {
        use crate::formato::yuv_a_rgb_para;
        use crate::hdr::{self, Curva};
        let (w, h) = (4usize, 2usize);
        let mut datos = Vec::new();
        for _ in 0..h {
            for x in 0..w {
                let nivel = if x < 2 { hdr::nits_a_pq(1000.0) } else { hdr::nits_a_pq(100.0) };
                datos.extend_from_slice(&hdr::a_p010([nivel; 3]).0.to_le_bytes());
            }
        }
        for _ in 0..w {
            datos.extend_from_slice(&(512u16 << 6).to_le_bytes());
        }
        let c = Copia {
            datos,
            sub: Sub::P010,
            ancho: w as u32,
            alto: h as u32,
            curva: Curva::Pq,
        };
        let mat = yuv_a_rgb_para(Matriz::Bt709, Rango::Limitado, Sub::P010, Curva::Pq);
        let b = a_bgr(&c, &mat).unwrap();
        assert!(b.px[..6].iter().all(|&v| v >= 252), "{:?}", &b.px[..12]);
        let gris = b.px[6];
        assert!((150..230).contains(&gris), "{gris}");
        assert_eq!(&b.px[6..9], &[gris; 3]);
        // Corto: nada.
        let mut corta = c;
        corta.datos.truncate(10);
        assert!(a_bgr(&corta, &mat).is_none());
        // Y210: un par blanco a 1000 nits.
        let (y, cb, cr) = hdr::a_p010([hdr::nits_a_pq(1000.0); 3]);
        let mut datos = Vec::new();
        for _ in 0..2 {
            for v in [y, cb, y, cr] {
                datos.extend_from_slice(&v.to_le_bytes());
            }
        }
        let c = Copia {
            datos,
            sub: Sub::Y210,
            ancho: 2,
            alto: 2,
            curva: Curva::Pq,
        };
        let b = a_bgr(&c, &mat).unwrap();
        assert!(b.px[..6].iter().all(|&v| v >= 252), "{:?}", &b.px[..6]);
    }

    /// Extra: achicar promedia cada bloque y mantiene la proporción.
    #[test]
    fn reducir_promedia() {
        let (w, h) = (6u32, 4u32);
        let paso = (6 * 3usize).div_ceil(4) * 4;
        let mut px = vec![0u8; paso * h as usize];
        // Mitad izquierda negra, mitad derecha blanca.
        for y in 0..h as usize {
            for x in 3..6 {
                px[y * paso + x * 3..y * paso + x * 3 + 3].fill(255);
            }
        }
        let img = Bgr { ancho: w, alto: h, paso, px };
        let c = reducir(&img, 2);
        assert_eq!((c.ancho, c.alto), (2, 1));
        assert_eq!(&c.px[..6], &[0, 0, 0, 255, 255, 255]);
        assert!((brillo(&img) - 127.5).abs() < 0.01);
        // Más grande que el original: igual.
        assert_eq!(reducir(&img, 100).ancho, 6);
    }

    /// Extra: la foto de la portada sale tras 20 s de juego y luego cada 3 min.
    #[test]
    fn la_portada_espera_a_que_se_juegue() {
        let t0 = std::time::Instant::now();
        let s = std::time::Duration::from_secs;
        let mut p = Portada::default();
        assert!(!p.toca(true, t0));
        assert!(!p.toca(true, t0 + s(19)));
        assert!(p.toca(true, t0 + s(20)));
        assert!(!p.toca(true, t0 + s(21)), "una sola vez");
        // Sin imagen se corta la racha; vuelve tras 20 s de imagen y 3 min desde la anterior.
        assert!(!p.toca(false, t0 + s(30)));
        assert!(!p.toca(true, t0 + s(40)));
        assert!(!p.toca(true, t0 + s(199)));
        assert!(p.toca(true, t0 + s(200)));
    }

    #[test]
    fn dib_va_de_abajo_arriba() {
        let img = Bgr {
            ancho: 1,
            alto: 2,
            paso: 4,
            px: vec![1, 1, 1, 0, 2, 2, 2, 0],
        };
        let d = dib(&img);
        assert_eq!(d.len(), 40 + 8);
        assert_eq!(&d[4..8], &1i32.to_le_bytes());
        assert_eq!(&d[8..12], &2i32.to_le_bytes(), "alto positivo");
        assert_eq!(d[40], 2, "primero la fila de abajo");
        assert_eq!(d[44], 1);
    }

    #[test]
    fn nombres_sin_pisar() {
        assert_eq!(nombre(2026, 11, 23, 8, 5, 3), "PS5 2026-11-23 08-05-03.png");
        assert_eq!(
            nombre_con("Xbox", (2026, 11, 23, 8, 5, 3), Formato::Jpg),
            "Xbox 2026-11-23 08-05-03.jpg"
        );
        let dir = std::env::temp_dir().join(format!("chiaki-foto-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let n = "PS5 prueba.png";
        assert_eq!(ruta_libre(&dir, n), dir.join(n));
        std::fs::write(dir.join(n), b"x").unwrap();
        assert_eq!(ruta_libre(&dir, n), dir.join("PS5 prueba (2).png"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn guarda_un_png_valido() {
        let mat = yuv_a_rgb(Matriz::Bt709, Rango::Limitado);
        let img = a_bgr(&yuy2(64, 36, 126, 128, 128), &mat).unwrap();
        let dir = std::env::temp_dir().join(format!("chiaki-png-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ruta = dir.join("prueba.png");
        guardar_png(&ruta, &img).unwrap();
        let b = std::fs::read(&ruta).unwrap();
        assert_eq!(&b[..8], b"\x89PNG\r\n\x1a\n");
        // IHDR: ancho y alto en big endian.
        assert_eq!(&b[16..20], &64u32.to_be_bytes());
        assert_eq!(&b[20..24], &36u32.to_be_bytes());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
