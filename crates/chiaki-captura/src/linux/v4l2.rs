// SPDX-License-Identifier: AGPL-3.0-only
// Extra: Axolot en Linux.
//! Captura de video con V4L2 (Video4Linux2), la API del kernel para cámaras y capturadoras.
//!
//! Va con `ioctl` directos sobre `/dev/videoN` en vez de un crate: lo que hace falta es poco
//! (enumerar, elegir formato, pedir búferes compartidos y leer fotogramas) y la interfaz del
//! kernel es estable. El crate `v4l` (MIT) lleva sin publicar desde 2023, `v4l2r` está pensado
//! para códecs y `nokhwa` arrastra medio ecosistema de imagen.
//!
//! Las estructuras siguen `<linux/videodev2.h>` para 64 bits; las pruebas comprueban su tamaño,
//! que es parte del número de cada `ioctl`.

use std::ffi::CString;
use std::os::fd::RawFd;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::formato::{Modo, Sub};

const fn fourcc(c: &[u8; 4]) -> u32 {
    (c[0] as u32) | (c[1] as u32) << 8 | (c[2] as u32) << 16 | (c[3] as u32) << 24
}

pub const YUYV: u32 = fourcc(b"YUYV");
pub const NV12: u32 = fourcc(b"NV12");
pub const MJPG: u32 = fourcc(b"MJPG");

const BUF_TYPE_VIDEO_CAPTURE: u32 = 1;
const MEMORY_MMAP: u32 = 1;
const FIELD_NONE: u32 = 1;
const CAP_VIDEO_CAPTURE: u32 = 0x0000_0001;
const CAP_STREAMING: u32 = 0x0400_0000;
const CAP_DEVICE_CAPS: u32 = 0x8000_0000;
const FRMSIZE_TYPE_DISCRETE: u32 = 1;
const FRMIVAL_TYPE_DISCRETE: u32 = 1;

#[repr(C)]
struct Capability {
    driver: [u8; 16],
    card: [u8; 32],
    bus_info: [u8; 32],
    version: u32,
    capabilities: u32,
    device_caps: u32,
    reserved: [u32; 3],
}

#[repr(C)]
struct FmtDesc {
    index: u32,
    tipo: u32,
    flags: u32,
    description: [u8; 32],
    pixelformat: u32,
    mbus_code: u32,
    reserved: [u32; 3],
}

#[repr(C)]
struct FrmSizeEnum {
    index: u32,
    pixel_format: u32,
    tipo: u32,
    /// Unión: discreto (ancho, alto) o por pasos (6 × u32).
    datos: [u32; 6],
    reserved: [u32; 2],
}

#[repr(C)]
struct FrmIvalEnum {
    index: u32,
    pixel_format: u32,
    width: u32,
    height: u32,
    tipo: u32,
    /// Unión: discreto (numerador, denominador) o por pasos (3 fracciones).
    datos: [u32; 6],
    reserved: [u32; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PixFormat {
    width: u32,
    height: u32,
    pixelformat: u32,
    field: u32,
    bytesperline: u32,
    sizeimage: u32,
    colorspace: u32,
    priv_: u32,
    flags: u32,
    ycbcr_enc: u32,
    quantization: u32,
    xfer_func: u32,
}

/// `struct v4l2_format`: la unión mide 200 bytes y va alineada a 8 (tiene punteros).
#[repr(C)]
struct Format {
    tipo: u32,
    _relleno: u32,
    pix: PixFormat,
    _resto: [u8; 200 - std::mem::size_of::<PixFormat>()],
}

/// `struct v4l2_streamparm` con `v4l2_captureparm` (la unión mide 200 bytes, alineada a 4).
#[repr(C)]
struct StreamParm {
    tipo: u32,
    capability: u32,
    capturemode: u32,
    numerador: u32,
    denominador: u32,
    extendedmode: u32,
    readbuffers: u32,
    _resto: [u32; 44],
}

#[repr(C)]
struct RequestBuffers {
    count: u32,
    tipo: u32,
    memory: u32,
    capabilities: u32,
    flags: u8,
    reserved: [u8; 3],
}

#[repr(C)]
struct Buffer {
    index: u32,
    tipo: u32,
    bytesused: u32,
    flags: u32,
    field: u32,
    timestamp: libc::timeval,
    timecode: [u32; 4],
    sequence: u32,
    memory: u32,
    /// Unión `m`: para MMAP, el desplazamiento (u32) en los primeros 4 bytes.
    m: u64,
    length: u32,
    reserved2: u32,
    request_fd: u32,
}

const fn ioc(dir: u64, nr: u64, tam: usize) -> libc::c_ulong {
    ((dir << 30) | ((tam as u64) << 16) | ((b'V' as u64) << 8) | nr) as libc::c_ulong
}
const LEE: u64 = 2;
const ESCRIBE: u64 = 1;
const AMBOS: u64 = 3;
const VIDIOC_QUERYCAP: libc::c_ulong = ioc(LEE, 0, std::mem::size_of::<Capability>());
const VIDIOC_ENUM_FMT: libc::c_ulong = ioc(AMBOS, 2, std::mem::size_of::<FmtDesc>());
const VIDIOC_S_FMT: libc::c_ulong = ioc(AMBOS, 5, std::mem::size_of::<Format>());
const VIDIOC_REQBUFS: libc::c_ulong = ioc(AMBOS, 8, std::mem::size_of::<RequestBuffers>());
const VIDIOC_QUERYBUF: libc::c_ulong = ioc(AMBOS, 9, std::mem::size_of::<Buffer>());
const VIDIOC_QBUF: libc::c_ulong = ioc(AMBOS, 15, std::mem::size_of::<Buffer>());
const VIDIOC_DQBUF: libc::c_ulong = ioc(AMBOS, 17, std::mem::size_of::<Buffer>());
const VIDIOC_STREAMON: libc::c_ulong = ioc(ESCRIBE, 18, std::mem::size_of::<libc::c_int>());
const VIDIOC_STREAMOFF: libc::c_ulong = ioc(ESCRIBE, 19, std::mem::size_of::<libc::c_int>());
const VIDIOC_S_PARM: libc::c_ulong = ioc(AMBOS, 22, std::mem::size_of::<StreamParm>());
const VIDIOC_ENUM_FRAMESIZES: libc::c_ulong = ioc(AMBOS, 74, std::mem::size_of::<FrmSizeEnum>());
const VIDIOC_ENUM_FRAMEINTERVALS: libc::c_ulong =
    ioc(AMBOS, 75, std::mem::size_of::<FrmIvalEnum>());

/// `ioctl` que reintenta si lo interrumpe una señal.
///
/// # Safety
/// `arg` tiene que ser la estructura que espera `pedido`.
unsafe fn xioctl<T>(fd: RawFd, pedido: libc::c_ulong, arg: *mut T) -> std::io::Result<()> {
    loop {
        // SAFETY: lo garantiza quien llama.
        if unsafe { libc::ioctl(fd, pedido, arg) } == 0 {
            return Ok(());
        }
        let e = std::io::Error::last_os_error();
        if e.kind() != std::io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}

fn texto(bytes: &[u8]) -> String {
    let fin = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..fin]).trim().to_owned()
}

/// Formato de V4L2 → el de [`crate::formato`].
pub fn sub_de(fourcc: u32) -> Sub {
    match fourcc {
        YUYV => Sub::Yuy2,
        NV12 => Sub::Nv12,
        MJPG => Sub::Mjpg,
        _ => Sub::Otro,
    }
}

fn fourcc_de(sub: Sub) -> Option<u32> {
    match sub {
        Sub::Yuy2 => Some(YUYV),
        Sub::Nv12 => Some(NV12),
        Sub::Mjpg => Some(MJPG),
        Sub::P010 | Sub::Y210 | Sub::Otro => None,
    }
}

/// Un dispositivo de captura de video.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Camara {
    /// `/dev/videoN`.
    pub ruta: PathBuf,
    /// Nombre que da el driver («USB Video», «MS2130»…).
    pub nombre: String,
    /// Por dónde está conectado («usb-0000:00:14.0-2», «platform:v4l2loopback-010»).
    pub bus: String,
}

/// ¿Parece una capturadora HDMI y no la cámara web? Las integradas en portátiles van por USB
/// igual, así que se mira el nombre: se descartan las que dicen ser cámara.
pub fn es_capturadora(nombre: &str) -> bool {
    let n = nombre.to_lowercase();
    !["webcam", "camera", "cam ", "facetime", "integrated", "ir "]
        .iter()
        .any(|p| n.contains(p))
        && !n.ends_with(" cam")
}

struct Fd(RawFd);

impl Drop for Fd {
    fn drop(&mut self) {
        // SAFETY: descriptor propio, se cierra una sola vez.
        unsafe { libc::close(self.0) };
    }
}

fn abrir(ruta: &Path) -> std::io::Result<Fd> {
    let c = CString::new(ruta.as_os_str().as_encoded_bytes())
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
    // SAFETY: ruta terminada en 0; O_NONBLOCK para no quedar colgado en DQBUF.
    let fd = unsafe {
        libc::open(
            c.as_ptr(),
            libc::O_RDWR | libc::O_NONBLOCK | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(Fd(fd))
}

fn capacidad(fd: &Fd) -> std::io::Result<Capability> {
    // SAFETY: estructura de solo enteros y bytes; el kernel la rellena.
    let mut cap: Capability = unsafe { std::mem::zeroed() };
    // SAFETY: `cap` es la estructura de VIDIOC_QUERYCAP.
    unsafe { xioctl(fd.0, VIDIOC_QUERYCAP, &mut cap)? };
    Ok(cap)
}

/// Los dispositivos que capturan video por búferes compartidos, ordenados por `/dev/videoN`.
pub fn camaras() -> Vec<Camara> {
    let mut rutas: Vec<PathBuf> = std::fs::read_dir("/dev")
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_prefix("video"))
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        })
        .collect();
    rutas.sort_by_key(|p| {
        p.file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n[5..].parse::<u32>().ok())
            .unwrap_or(u32::MAX)
    });
    let mut v = Vec::new();
    for ruta in rutas {
        let Ok(fd) = abrir(&ruta) else { continue };
        let Ok(cap) = capacidad(&fd) else { continue };
        // Un mismo aparato publica varios nodos (video y metadatos): solo los que capturan.
        let caps = if cap.capabilities & CAP_DEVICE_CAPS != 0 {
            cap.device_caps
        } else {
            cap.capabilities
        };
        if caps & CAP_VIDEO_CAPTURE == 0 || caps & CAP_STREAMING == 0 {
            continue;
        }
        v.push(Camara {
            ruta,
            nombre: texto(&cap.card),
            bus: texto(&cap.bus_info),
        });
    }
    v
}

/// La capturadora a usar: la que se pidió (por ruta o por parte del nombre), o la primera que no
/// parezca una cámara web.
pub fn capturadora(preferida: Option<&str>) -> Option<Camara> {
    let todas = camaras();
    if let Some(p) = preferida.map(str::trim).filter(|p| !p.is_empty()) {
        let minus = p.to_lowercase();
        return todas
            .into_iter()
            .find(|c| c.ruta == Path::new(p) || c.nombre.to_lowercase().contains(&minus));
    }
    todas.into_iter().find(|c| es_capturadora(&c.nombre))
}

/// Los modos (formato, tamaño y fotogramas por segundo) que ofrece un dispositivo.
pub fn modos(camara: &Camara) -> std::io::Result<Vec<Modo>> {
    let fd = abrir(&camara.ruta)?;
    let mut v = Vec::new();
    for i in 0..64 {
        // SAFETY: estructuras de solo enteros; cada ioctl recibe la suya.
        let mut f: FmtDesc = unsafe { std::mem::zeroed() };
        f.index = i;
        f.tipo = BUF_TYPE_VIDEO_CAPTURE;
        // SAFETY: `f` es la estructura de VIDIOC_ENUM_FMT.
        if unsafe { xioctl(fd.0, VIDIOC_ENUM_FMT, &mut f) }.is_err() {
            break;
        }
        let sub = sub_de(f.pixelformat);
        for j in 0..128 {
            // SAFETY: igual que arriba.
            let mut t: FrmSizeEnum = unsafe { std::mem::zeroed() };
            t.index = j;
            t.pixel_format = f.pixelformat;
            // SAFETY: `t` es la estructura de VIDIOC_ENUM_FRAMESIZES.
            if unsafe { xioctl(fd.0, VIDIOC_ENUM_FRAMESIZES, &mut t) }.is_err() {
                break;
            }
            // Por pasos (rangos continuos): se toma el máximo, que es lo que interesa.
            let (ancho, alto) = if t.tipo == FRMSIZE_TYPE_DISCRETE {
                (t.datos[0], t.datos[1])
            } else {
                (t.datos[1], t.datos[4])
            };
            let mut alguno = false;
            for k in 0..64 {
                // SAFETY: igual que arriba.
                let mut r: FrmIvalEnum = unsafe { std::mem::zeroed() };
                r.index = k;
                r.pixel_format = f.pixelformat;
                r.width = ancho;
                r.height = alto;
                // SAFETY: `r` es la estructura de VIDIOC_ENUM_FRAMEINTERVALS.
                if unsafe { xioctl(fd.0, VIDIOC_ENUM_FRAMEINTERVALS, &mut r) }.is_err() {
                    break;
                }
                // El intervalo es tiempo por fotograma: los fps son la fracción al revés.
                let (num, den) = (r.datos[0], r.datos[1]);
                if num > 0 && den > 0 {
                    v.push(Modo {
                        indice: v.len() as u32,
                        sub,
                        ancho,
                        alto,
                        fps_num: den,
                        fps_den: num,
                    });
                    alguno = true;
                }
                if r.tipo != FRMIVAL_TYPE_DISCRETE {
                    break;
                }
            }
            if !alguno {
                // Driver que no enumera intervalos: se supone 30 fps.
                v.push(Modo {
                    indice: v.len() as u32,
                    sub,
                    ancho,
                    alto,
                    fps_num: 30,
                    fps_den: 1,
                });
            }
            if t.tipo != FRMSIZE_TYPE_DISCRETE {
                break;
            }
        }
    }
    Ok(v)
}

/// Un fotograma tal como salió del dispositivo.
pub struct Crudo<'a> {
    pub datos: &'a [u8],
    pub sub: Sub,
    pub ancho: u32,
    pub alto: u32,
    /// Bytes por fila del primer plano (0 en MJPEG).
    pub paso: u32,
}

struct Mapa {
    ptr: *mut libc::c_void,
    largo: usize,
}

/// Captura en marcha: búferes del kernel mapeados en memoria.
pub struct Captura {
    fd: Fd,
    mapas: Vec<Mapa>,
    sub: Sub,
    ancho: u32,
    alto: u32,
    paso: u32,
}

// SAFETY: los mapas son memoria propia de esta captura; solo se usan desde el hilo que la tiene.
unsafe impl Send for Captura {}

impl Captura {
    /// Abre el dispositivo en `modo` y empieza a capturar.
    pub fn abrir(camara: &Camara, modo: &Modo) -> std::io::Result<Captura> {
        let invalido = || std::io::Error::from(std::io::ErrorKind::InvalidInput);
        let pixelformat = fourcc_de(modo.sub).ok_or_else(invalido)?;
        let fd = abrir(&camara.ruta)?;

        // SAFETY: estructuras de solo enteros; cada ioctl recibe la suya.
        let mut f: Format = unsafe { std::mem::zeroed() };
        f.tipo = BUF_TYPE_VIDEO_CAPTURE;
        f.pix.width = modo.ancho;
        f.pix.height = modo.alto;
        f.pix.pixelformat = pixelformat;
        f.pix.field = FIELD_NONE;
        // SAFETY: `f` es la estructura de VIDIOC_S_FMT.
        unsafe { xioctl(fd.0, VIDIOC_S_FMT, &mut f)? };
        if f.pix.pixelformat != pixelformat {
            return Err(invalido());
        }

        // SAFETY: igual que arriba.
        let mut p: StreamParm = unsafe { std::mem::zeroed() };
        p.tipo = BUF_TYPE_VIDEO_CAPTURE;
        p.numerador = modo.fps_den.max(1);
        p.denominador = modo.fps_num.max(1);
        // Hay drivers que no dejan cambiar los fps: no es motivo para no capturar.
        // SAFETY: `p` es la estructura de VIDIOC_S_PARM.
        if let Err(e) = unsafe { xioctl(fd.0, VIDIOC_S_PARM, &mut p) } {
            tracing::debug!("capture: VIDIOC_S_PARM failed: {e}");
        }

        // Pocos búferes: cada uno en cola es un fotograma de retraso posible.
        // SAFETY: igual que arriba.
        let mut r: RequestBuffers = unsafe { std::mem::zeroed() };
        r.count = 3;
        r.tipo = BUF_TYPE_VIDEO_CAPTURE;
        r.memory = MEMORY_MMAP;
        // SAFETY: `r` es la estructura de VIDIOC_REQBUFS.
        unsafe { xioctl(fd.0, VIDIOC_REQBUFS, &mut r)? };
        if r.count == 0 {
            return Err(std::io::Error::from(std::io::ErrorKind::OutOfMemory));
        }

        let mut captura = Captura {
            fd,
            mapas: Vec::new(),
            sub: modo.sub,
            ancho: f.pix.width,
            alto: f.pix.height,
            paso: f.pix.bytesperline,
        };
        for i in 0..r.count {
            // SAFETY: igual que arriba.
            let mut b: Buffer = unsafe { std::mem::zeroed() };
            b.index = i;
            b.tipo = BUF_TYPE_VIDEO_CAPTURE;
            b.memory = MEMORY_MMAP;
            // SAFETY: `b` es la estructura de VIDIOC_QUERYBUF.
            unsafe { xioctl(captura.fd.0, VIDIOC_QUERYBUF, &mut b)? };
            let desplazamiento = (b.m & 0xffff_ffff) as libc::off_t;
            // SAFETY: mapa compartido de un búfer que el kernel acaba de describir.
            let ptr = unsafe {
                libc::mmap(
                    std::ptr::null_mut(),
                    b.length as usize,
                    libc::PROT_READ | libc::PROT_WRITE,
                    libc::MAP_SHARED,
                    captura.fd.0,
                    desplazamiento,
                )
            };
            if ptr == libc::MAP_FAILED {
                return Err(std::io::Error::last_os_error());
            }
            captura.mapas.push(Mapa {
                ptr,
                largo: b.length as usize,
            });
            // SAFETY: `b` describe un búfer recién mapeado; se pone en cola.
            unsafe { xioctl(captura.fd.0, VIDIOC_QBUF, &mut b)? };
        }
        let mut tipo = BUF_TYPE_VIDEO_CAPTURE as libc::c_int;
        // SAFETY: VIDIOC_STREAMON recibe un entero con el tipo de búfer.
        unsafe { xioctl(captura.fd.0, VIDIOC_STREAMON, &mut tipo)? };
        Ok(captura)
    }

    /// Tamaño real que aceptó el driver.
    pub fn tamano(&self) -> (u32, u32) {
        (self.ancho, self.alto)
    }

    /// Espera el siguiente fotograma (como mucho `espera`) y se lo pasa a `f`. Si hay varios en
    /// cola entrega solo el más nuevo: los atrasados se devuelven al driver sin mirarlos.
    /// `Ok(false)` = no llegó ninguno a tiempo.
    pub fn leer(&mut self, espera: Duration, f: impl FnOnce(Crudo<'_>)) -> std::io::Result<bool> {
        let mut pfd = libc::pollfd {
            fd: self.fd.0,
            events: libc::POLLIN,
            revents: 0,
        };
        let ms = espera.as_millis().min(i32::MAX as u128) as libc::c_int;
        // SAFETY: un solo pollfd válido.
        let listo = unsafe { libc::poll(&mut pfd, 1, ms) };
        if listo < 0 {
            let e = std::io::Error::last_os_error();
            return if e.kind() == std::io::ErrorKind::Interrupted {
                Ok(false)
            } else {
                Err(e)
            };
        }
        if listo == 0 {
            return Ok(false);
        }
        if pfd.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
            return Err(std::io::Error::from(std::io::ErrorKind::BrokenPipe));
        }
        let mut ultimo: Option<Buffer> = None;
        loop {
            // SAFETY: estructura de solo enteros.
            let mut b: Buffer = unsafe { std::mem::zeroed() };
            b.tipo = BUF_TYPE_VIDEO_CAPTURE;
            b.memory = MEMORY_MMAP;
            // SAFETY: `b` es la estructura de VIDIOC_DQBUF.
            match unsafe { xioctl(self.fd.0, VIDIOC_DQBUF, &mut b) } {
                Ok(()) => {
                    if let Some(mut viejo) = ultimo.replace(b) {
                        // SAFETY: se devuelve al driver un búfer que acabamos de sacar.
                        unsafe { xioctl(self.fd.0, VIDIOC_QBUF, &mut viejo)? };
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e),
            }
        }
        let Some(mut b) = ultimo else {
            return Ok(false);
        };
        if let Some(mapa) = self.mapas.get(b.index as usize) {
            let largo = (b.bytesused as usize).min(mapa.largo);
            // SAFETY: el búfer es nuestro hasta que se vuelva a poner en cola, más abajo.
            let datos = unsafe { std::slice::from_raw_parts(mapa.ptr.cast::<u8>(), largo) };
            f(Crudo {
                datos,
                sub: self.sub,
                ancho: self.ancho,
                alto: self.alto,
                paso: self.paso,
            });
        }
        // SAFETY: se devuelve al driver el búfer ya leído.
        unsafe { xioctl(self.fd.0, VIDIOC_QBUF, &mut b)? };
        Ok(true)
    }
}

impl Drop for Captura {
    fn drop(&mut self) {
        let mut tipo = BUF_TYPE_VIDEO_CAPTURE as libc::c_int;
        // SAFETY: se para la captura y se sueltan los mapas antes de cerrar el descriptor.
        unsafe {
            let _ = xioctl(self.fd.0, VIDIOC_STREAMOFF, &mut tipo);
            for m in &self.mapas {
                libc::munmap(m.ptr, m.largo);
            }
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// El tamaño de cada estructura es parte del número del ioctl: si no coincide con el del
    /// kernel (64 bits), la llamada falla con ENOTTY.
    #[test]
    fn tamanos_como_en_videodev2_h() {
        assert_eq!(std::mem::size_of::<Capability>(), 104);
        assert_eq!(std::mem::size_of::<FmtDesc>(), 64);
        assert_eq!(std::mem::size_of::<FrmSizeEnum>(), 44);
        assert_eq!(std::mem::size_of::<FrmIvalEnum>(), 52);
        assert_eq!(std::mem::size_of::<PixFormat>(), 48);
        assert_eq!(std::mem::size_of::<Format>(), 208);
        assert_eq!(std::mem::size_of::<StreamParm>(), 204);
        assert_eq!(std::mem::size_of::<RequestBuffers>(), 20);
        assert_eq!(std::mem::size_of::<Buffer>(), 88);
        // Los mismos números que da <linux/videodev2.h>.
        assert_eq!(VIDIOC_QUERYCAP, 0x8068_5600);
        assert_eq!(VIDIOC_S_FMT, 0xc0d0_5605);
        assert_eq!(VIDIOC_DQBUF, 0xc058_5611);
        assert_eq!(VIDIOC_STREAMON, 0x4004_5612);
    }

    #[test]
    fn formatos_y_nombres() {
        assert_eq!(sub_de(YUYV), Sub::Yuy2);
        assert_eq!(sub_de(NV12), Sub::Nv12);
        assert_eq!(sub_de(MJPG), Sub::Mjpg);
        assert_eq!(sub_de(fourcc(b"H264")), Sub::Otro);
        assert_eq!(YUYV, 0x5659_5559);
        assert!(es_capturadora("USB Video"));
        assert!(es_capturadora("MS2130: USB3.0 Capture"));
        assert!(!es_capturadora("Integrated Webcam"));
        assert!(!es_capturadora("HD Pro Webcam C920"));
        assert!(!es_capturadora("FaceTime HD Camera"));
        assert_eq!(texto(b"USB Video\0\0\0"), "USB Video");
    }
}
