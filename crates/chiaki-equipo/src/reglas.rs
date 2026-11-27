//! Reglas puras: de lo que puede hacer el PC ([`Equipo`]) a los ajustes de stream.
//!
//! - **Resolución**: la más alta que aguanten a la vez el decodificador (el de la GPU o, sin
//!   él, el procesador), la pantalla, el Wi‑Fi y la memoria; como mucho 1080p (lo máximo de
//!   Remote Play). El remoto (por internet) se queda en 720p salvo que ya tuviera 1080p y el PC
//!   pueda.
//! - **Códec**: H.265 si la GPU lo decodifica (misma calidad con menos datos); si no, H.264,
//!   que el procesador decodifica con menos trabajo. «H.265 HDR» nunca se elige solo, pero se
//!   respeta si ya estaba y la GPU decodifica HEVC de 10 bits.
//! - **FPS**: 60, salvo pantallas de menos de 50 Hz o un procesador de 2 hilos sin ayuda de la
//!   GPU.
//! - **Extras**: superresolución AMD con una Radeon, RTX Video donde el driver lo hace, y
//!   subtítulos apagados si whisper tendría que correr en un procesador de 4 hilos o menos
//!   (le quitaría tiempo al video mientras juegas).

use chiaki_settings::settings::{Codec, FpsPreset, ResolutionPreset, Settings};

use crate::{Equipo, Pantalla, Red};

/// Lo máximo de Remote Play.
const MAXIMO: u32 = 1080;

/// Las claves que tocan estas reglas. Al abrir Axolot se rellenan solo las que falten.
pub const CLAVES: [&str; 14] = [
    "settings/resolution_local_ps5",
    "settings/resolution_remote_ps5",
    "settings/resolution_local_ps4",
    "settings/resolution_remote_ps4",
    "settings/fps_local_ps5",
    "settings/fps_remote_ps5",
    "settings/fps_local_ps4",
    "settings/fps_remote_ps4",
    "settings/codec_local_ps5",
    "settings/codec_remote_ps5",
    "settings/amd_vsr",
    "settings/nv_rtx_vsr",
    "settings/nv_rtx_hdr",
    "plus/subtitulos",
];

/// Qué bajó la resolución local de 1080p.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limite {
    /// Nada: 1080p.
    Ninguno,
    Pantalla {
        ancho: u32,
        alto: u32,
    },
    WiFi {
        mbps: u64,
    },
    Memoria {
        mib: u64,
    },
    /// La GPU no decodifica el video: lo hace el procesador.
    Procesador {
        hilos: u32,
    },
    /// La GPU no decodifica más grande.
    Grafica,
}

/// Lo que ya hay guardado y cuenta para decidir (lo que se respeta si el PC puede).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Actual {
    pub resolucion_remota: ResolutionPreset,
    pub resolucion_ps4_local: ResolutionPreset,
    pub resolucion_ps4_remota: ResolutionPreset,
    pub codec_local: Codec,
    pub codec_remoto: Codec,
}

impl Actual {
    pub fn de(s: &Settings) -> Actual {
        Actual {
            resolucion_remota: s.resolution_remote_ps5(),
            resolucion_ps4_local: s.resolution_local_ps4(),
            resolucion_ps4_remota: s.resolution_remote_ps4(),
            codec_local: s.codec_local_ps5(),
            codec_remoto: s.codec_remote_ps5(),
        }
    }
}

/// Los ajustes que le convienen a este PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Recomendacion {
    /// PS5 en casa.
    pub resolucion_local: ResolutionPreset,
    /// PS5 por internet.
    pub resolucion_remota: ResolutionPreset,
    pub resolucion_ps4_local: ResolutionPreset,
    pub resolucion_ps4_remota: ResolutionPreset,
    /// PS5 (en casa y por internet).
    pub fps: FpsPreset,
    /// PS4 (siempre H.264).
    pub fps_ps4: FpsPreset,
    pub codec_local: Codec,
    pub codec_remoto: Codec,
    /// El video de la PS5 lo decodifica la GPU.
    pub por_gpu: bool,
    pub amd_sr: bool,
    pub rtx_vsr: bool,
    pub rtx_hdr: bool,
    /// `Some(false)`: apagar los subtítulos; `None`: dejarlos como estén.
    pub subtitulos: Option<bool>,
    pub limite: Limite,
}

/// La resolución más alta que cabe en `l` líneas.
fn resolucion(l: u32) -> ResolutionPreset {
    match l {
        1080.. => ResolutionPreset::P1080,
        720.. => ResolutionPreset::P720,
        540.. => ResolutionPreset::P540,
        _ => ResolutionPreset::P360,
    }
}

/// Líneas de un video 16:9 a pantalla completa (en 1280×1024 el video ocupa 1280×720).
fn lineas_de_pantalla(p: Pantalla) -> u32 {
    let l = p.alto.min(p.ancho * 9 / 16);
    // Bajar 1080p a 800 líneas o más se ve mejor que subir 720p; con 768 o menos, 720p basta.
    match l {
        800.. => 1080,
        720.. => 720,
        540.. => 540,
        _ => 360,
    }
}

/// Lo que decodifica el procesador solo (ffmpeg con varios hilos). HEVC cuesta cerca del
/// doble que H.264.
fn por_procesador(hilos: u32, hevc: bool) -> u32 {
    match if hevc { hilos / 2 } else { hilos } {
        8.. => 1080,
        4.. => 720,
        _ => 540,
    }
}

/// Hasta cuántas líneas se decodifica un códec y si lo hace la GPU.
fn decodificacion(e: &Equipo, hevc: bool) -> (u32, bool) {
    match if hevc {
        e.decodifica.hevc
    } else {
        e.decodifica.h264
    } {
        Some(l) => (l, true),
        None => (por_procesador(e.hilos, hevc), false),
    }
}

fn fps(e: &Equipo, por_gpu: bool) -> FpsPreset {
    let hz_bajo = e.pantalla.is_some_and(|p| (2..50).contains(&p.hz));
    if hz_bajo || (!por_gpu && e.hilos <= 2) {
        FpsPreset::Fps30
    } else {
        FpsPreset::Fps60
    }
}

/// 1080p si ya estaba y el PC puede; si no, como mucho 720p (lo de siempre de Remote Play).
fn respetar_1080(actual: ResolutionPreset, puede: u32) -> ResolutionPreset {
    if actual == ResolutionPreset::P1080 && puede >= MAXIMO {
        ResolutionPreset::P1080
    } else {
        resolucion(puede.min(720))
    }
}

/// Los ajustes que le convienen a `e`.
pub fn recomendar(e: &Equipo, a: &Actual) -> Recomendacion {
    // Techos que no dependen del códec: manda el más bajo.
    let mut techo = (MAXIMO, Limite::Ninguno);
    let mut bajar = |l: u32, por: Limite| {
        if l < techo.0 {
            techo = (l, por);
        }
    };
    if let Some(p) = e.pantalla {
        bajar(
            lineas_de_pantalla(p),
            Limite::Pantalla {
                ancho: p.ancho,
                alto: p.alto,
            },
        );
    }
    if let Red::WiFi { mbps } = e.red {
        // Un Wi‑Fi de 2,4 GHz (72–90 Mb/s de enlace) no da para 1080p sin cortes.
        if mbps > 0 && mbps < 100 {
            bajar(720, Limite::WiFi { mbps });
        }
    }
    if e.ram_mib > 0 && e.ram_mib < 3000 {
        bajar(720, Limite::Memoria { mib: e.ram_mib });
    }
    let (techo, limite_techo) = techo;

    // Códec: el que deje más resolución; a igualdad, el que decodifica la GPU y, si los dos van
    // por la GPU, H.265. Por el procesador, H.264 (cuesta menos).
    let (l265, gpu265) = decodificacion(e, true);
    let (l264, gpu264) = decodificacion(e, false);
    let con265 = (l265.min(techo), gpu265);
    let con264 = (l264.min(techo), gpu264);
    let hevc = con265 > con264 || (con265 == con264 && gpu265);
    let (dec, por_gpu) = if hevc { (l265, gpu265) } else { (l264, gpu264) };
    let local = dec.min(techo);
    let limite = if dec < techo {
        if por_gpu {
            Limite::Grafica
        } else {
            Limite::Procesador { hilos: e.hilos }
        }
    } else {
        limite_techo
    };

    let codec = if hevc { Codec::H265 } else { Codec::H264 };
    let hdr_posible = hevc && e.decodifica.hevc10.is_some_and(|l| l >= local);
    let codec_de = |actual: Codec| {
        if actual == Codec::H265Hdr && hdr_posible {
            Codec::H265Hdr
        } else {
            codec
        }
    };

    let ps4 = l264.min(techo);
    Recomendacion {
        resolucion_local: resolucion(local),
        resolucion_remota: respetar_1080(a.resolucion_remota, local),
        resolucion_ps4_local: respetar_1080(a.resolucion_ps4_local, ps4),
        resolucion_ps4_remota: respetar_1080(a.resolucion_ps4_remota, ps4),
        fps: fps(e, por_gpu),
        fps_ps4: fps(e, gpu264),
        codec_local: codec_de(a.codec_local),
        codec_remoto: codec_de(a.codec_remoto),
        por_gpu,
        amd_sr: e.es_amd(),
        rtx_vsr: e.rtx_vsr,
        rtx_hdr: e.rtx_hdr,
        subtitulos: (e.hilos <= 4 && !e.whisper_gpu).then_some(false),
        limite,
    }
}

/// Lo que cambió al aplicar (para el aviso).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cambio {
    /// Resolución de la PS5 en casa.
    Resolucion(ResolutionPreset),
    /// Resolución de la PS5 por internet.
    ResolucionRemota(ResolutionPreset),
    Fps(FpsPreset),
    Codec(Codec),
    /// Resolución o fps de la PS4.
    Ps4,
    AmdSr(bool),
    RtxVsr(bool),
    RtxHdr(bool),
    Subtitulos(bool),
}

/// ¿Falta alguna de las [`CLAVES`]? (Si no, al abrir no hace falta mirar el PC.)
pub fn faltan(s: &Settings) -> bool {
    CLAVES.iter().any(|k| !s.has_key(k))
}

/// Como [`poner`], para una resolución: si cambia, su bitrate vuelve a automático (igual que en
/// Ajustes › Stream, donde el automático depende de la resolución).
fn poner_resolucion(
    s: &mut Settings,
    todas: bool,
    clave: &str,
    nueva: ResolutionPreset,
    leer: fn(&Settings) -> ResolutionPreset,
    escribir: fn(&mut Settings, ResolutionPreset),
    bitrate: fn(&mut Settings, u64),
) -> bool {
    let cambio = poner(s, todas, clave, nueva, leer, escribir);
    if cambio {
        bitrate(s, 0);
    }
    cambio
}

/// Escribe una clave (todas, o solo si falta) y dice si cambió su valor.
fn poner<T: PartialEq + Copy>(
    s: &mut Settings,
    todas: bool,
    clave: &str,
    nuevo: T,
    leer: fn(&Settings) -> T,
    escribir: fn(&mut Settings, T),
) -> bool {
    if !todas && s.has_key(clave) {
        return false;
    }
    let antes = leer(s);
    escribir(s, nuevo);
    antes != nuevo
}

/// Escribe `r` en los ajustes (sin guardar el archivo): con `todas` todas las [`CLAVES`]; si no,
/// solo las que nunca se guardaron. Devuelve lo que cambió.
pub fn aplicar(s: &mut Settings, r: &Recomendacion, todas: bool) -> Vec<Cambio> {
    let mut v = Vec::new();
    let [
        res_l,
        res_r,
        ps4_l,
        ps4_r,
        fps_l,
        fps_r,
        fps4_l,
        fps4_r,
        cod_l,
        cod_r,
        amd,
        vsr,
        hdr,
        sub,
    ] = CLAVES;
    if poner_resolucion(
        s,
        todas,
        res_l,
        r.resolucion_local,
        Settings::resolution_local_ps5,
        Settings::set_resolution_local_ps5,
        Settings::set_bitrate_local_ps5,
    ) {
        v.push(Cambio::Resolucion(r.resolucion_local));
    }
    if poner_resolucion(
        s,
        todas,
        res_r,
        r.resolucion_remota,
        Settings::resolution_remote_ps5,
        Settings::set_resolution_remote_ps5,
        Settings::set_bitrate_remote_ps5,
    ) {
        v.push(Cambio::ResolucionRemota(r.resolucion_remota));
    }
    let fps_l = poner(
        s,
        todas,
        fps_l,
        r.fps,
        Settings::fps_local_ps5,
        Settings::set_fps_local_ps5,
    );
    let fps_r = poner(
        s,
        todas,
        fps_r,
        r.fps,
        Settings::fps_remote_ps5,
        Settings::set_fps_remote_ps5,
    );
    if fps_l || fps_r {
        v.push(Cambio::Fps(r.fps));
    }
    let cod_l = poner(
        s,
        todas,
        cod_l,
        r.codec_local,
        Settings::codec_local_ps5,
        Settings::set_codec_local_ps5,
    );
    let cod_r = poner(
        s,
        todas,
        cod_r,
        r.codec_remoto,
        Settings::codec_remote_ps5,
        Settings::set_codec_remote_ps5,
    );
    if cod_l || cod_r {
        v.push(Cambio::Codec(r.codec_local));
    }
    let ps4 = [
        poner_resolucion(
            s,
            todas,
            ps4_l,
            r.resolucion_ps4_local,
            Settings::resolution_local_ps4,
            Settings::set_resolution_local_ps4,
            Settings::set_bitrate_local_ps4,
        ),
        poner_resolucion(
            s,
            todas,
            ps4_r,
            r.resolucion_ps4_remota,
            Settings::resolution_remote_ps4,
            Settings::set_resolution_remote_ps4,
            Settings::set_bitrate_remote_ps4,
        ),
        poner(
            s,
            todas,
            fps4_l,
            r.fps_ps4,
            Settings::fps_local_ps4,
            Settings::set_fps_local_ps4,
        ),
        poner(
            s,
            todas,
            fps4_r,
            r.fps_ps4,
            Settings::fps_remote_ps4,
            Settings::set_fps_remote_ps4,
        ),
    ];
    if ps4.contains(&true) {
        v.push(Cambio::Ps4);
    }
    if poner(
        s,
        todas,
        amd,
        r.amd_sr,
        Settings::amd_vsr_enabled,
        Settings::set_amd_vsr_enabled,
    ) {
        v.push(Cambio::AmdSr(r.amd_sr));
    }
    if poner(
        s,
        todas,
        vsr,
        r.rtx_vsr,
        Settings::nv_rtx_vsr_enabled,
        Settings::set_nv_rtx_vsr_enabled,
    ) {
        v.push(Cambio::RtxVsr(r.rtx_vsr));
    }
    if poner(
        s,
        todas,
        hdr,
        r.rtx_hdr,
        Settings::nv_rtx_hdr_enabled,
        Settings::set_nv_rtx_hdr_enabled,
    ) {
        v.push(Cambio::RtxHdr(r.rtx_hdr));
    }
    // Sin recomendación se guarda lo que haya, para que la clave deje de faltar.
    let subtitulos = r.subtitulos.unwrap_or_else(|| s.plus_subtitulos());
    if poner(
        s,
        todas,
        sub,
        subtitulos,
        Settings::plus_subtitulos,
        Settings::set_plus_subtitulos,
    ) {
        v.push(Cambio::Subtitulos(subtitulos));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Decodifica, Fabricante, Gpu};
    use ResolutionPreset::{P540, P720, P1080};

    fn gpu(nombre: &str, fabricante: Fabricante) -> Option<Gpu> {
        Some(Gpu {
            nombre: nombre.into(),
            fabricante,
            vram_mib: 2048,
        })
    }

    fn pantalla(ancho: u32, alto: u32, hz: u32) -> Option<Pantalla> {
        Some(Pantalla { ancho, alto, hz })
    }

    const SOLO_H264: Decodifica = Decodifica {
        h264: Some(1080),
        hevc: None,
        hevc10: None,
    };
    const HEVC_8: Decodifica = Decodifica {
        h264: Some(2160),
        hevc: Some(2160),
        hevc10: None,
    };
    const HEVC_10: Decodifica = Decodifica {
        h264: Some(2160),
        hevc: Some(2160),
        hevc10: Some(2160),
    };

    fn equipo(
        gpu: Option<Gpu>,
        decodifica: Decodifica,
        hilos: u32,
        ram_gib: u64,
        pantalla: Option<Pantalla>,
        red: Red,
    ) -> Equipo {
        Equipo {
            gpu,
            decodifica,
            hilos,
            ram_mib: ram_gib * 1024,
            pantalla,
            red,
            rtx_vsr: false,
            rtx_hdr: false,
            whisper_gpu: false,
        }
    }

    fn por_defecto(e: &Equipo) -> Recomendacion {
        recomendar(e, &Actual::default())
    }

    const CABLE: Red = Red::Cable { mbps: 1000 };

    /// 2012, oficina: i3-3220 (4 hilos), HD 2500 (H.264 sí, HEVC no), 4 GB, 1366×768.
    #[test]
    fn oficina_2012() {
        let e = equipo(
            gpu("Intel(R) HD Graphics 2500", Fabricante::Intel),
            SOLO_H264,
            4,
            4,
            pantalla(1366, 768, 60),
            Red::Cable { mbps: 100 },
        );
        let r = por_defecto(&e);
        assert_eq!(r.resolucion_local, P720);
        assert_eq!(r.codec_local, Codec::H264);
        assert_eq!(r.fps, FpsPreset::Fps60);
        assert!(r.por_gpu && !r.amd_sr);
        assert_eq!(
            r.limite,
            Limite::Pantalla {
                ancho: 1366,
                alto: 768
            }
        );
        // whisper en 4 hilos le quitaría tiempo al video.
        assert_eq!(r.subtitulos, Some(false));
    }

    /// 2012, para jugar: i5-3570K, GTX 660 (Kepler: sin HEVC), 8 GB, 1080p por cable.
    #[test]
    fn gamer_2012() {
        let e = equipo(
            gpu("NVIDIA GeForce GTX 660", Fabricante::Nvidia),
            SOLO_H264,
            4,
            8,
            pantalla(1920, 1080, 60),
            CABLE,
        );
        let r = por_defecto(&e);
        assert_eq!(r.resolucion_local, P1080);
        assert_eq!(r.codec_local, Codec::H264);
        assert_eq!(r.limite, Limite::Ninguno);
        assert_eq!(r.resolucion_remota, P720);
    }

    /// Portátil viejo de 2 hilos sin decodificador usable, 2 GB y Wi‑Fi de 2,4 GHz.
    #[test]
    fn portatil_de_2_hilos_sin_gpu() {
        let e = equipo(
            None,
            Decodifica::default(),
            2,
            2,
            pantalla(1366, 768, 60),
            Red::WiFi { mbps: 65 },
        );
        let r = por_defecto(&e);
        assert_eq!(r.resolucion_local, P540);
        assert_eq!(r.codec_local, Codec::H264);
        assert_eq!(r.fps, FpsPreset::Fps30);
        assert!(!r.por_gpu);
        assert_eq!(r.limite, Limite::Procesador { hilos: 2 });
        assert_eq!(r.resolucion_ps4_local, P540);
    }

    /// 2016: i5-6200U (HD 520: HEVC de 8 bits), 8 GB, 1080p y Wi‑Fi de 5 GHz.
    #[test]
    fn portatil_2016() {
        let e = equipo(
            gpu("Intel(R) HD Graphics 520", Fabricante::Intel),
            HEVC_8,
            4,
            8,
            pantalla(1920, 1080, 60),
            Red::WiFi { mbps: 433 },
        );
        let r = por_defecto(&e);
        assert_eq!(r.resolucion_local, P1080);
        assert_eq!(r.codec_local, Codec::H265);
        assert_eq!(r.fps, FpsPreset::Fps60);
    }

    /// 2020: Ryzen 5 3600, RX 5700, 16 GB, 1440p a 144 Hz por cable.
    #[test]
    fn radeon_2020() {
        let e = equipo(
            gpu("AMD Radeon RX 5700", Fabricante::Amd),
            HEVC_10,
            12,
            16,
            pantalla(2560, 1440, 144),
            CABLE,
        );
        let r = por_defecto(&e);
        assert_eq!(r.resolucion_local, P1080);
        assert_eq!(r.codec_local, Codec::H265);
        assert!(r.amd_sr && !r.rtx_vsr);
        assert_eq!(r.subtitulos, None);
        assert_eq!(r.limite, Limite::Ninguno);
    }

    /// 2025: 20 hilos, RTX con RTX Video, 32 GB, 4K a 120 Hz.
    #[test]
    fn rtx_2025() {
        let mut e = equipo(
            gpu("NVIDIA GeForce RTX 5070 Ti", Fabricante::Nvidia),
            HEVC_10,
            20,
            32,
            pantalla(3840, 2160, 120),
            CABLE,
        );
        e.rtx_vsr = true;
        e.rtx_hdr = true;
        let r = por_defecto(&e);
        assert_eq!(r.resolucion_local, P1080);
        assert_eq!(r.codec_local, Codec::H265);
        assert!(r.rtx_vsr && r.rtx_hdr && !r.amd_sr);
    }

    #[test]
    fn tele_a_30_hz() {
        let e = equipo(None, HEVC_8, 8, 8, pantalla(3840, 2160, 30), CABLE);
        assert_eq!(por_defecto(&e).fps, FpsPreset::Fps30);
        // 0/1 Hz = la predeterminada del monitor: no se sabe, 60.
        let e = equipo(None, HEVC_8, 8, 8, pantalla(1920, 1080, 1), CABLE);
        assert_eq!(por_defecto(&e).fps, FpsPreset::Fps60);
    }

    #[test]
    fn wifi_lento_baja_a_720() {
        let e = equipo(
            None,
            HEVC_10,
            16,
            16,
            pantalla(1920, 1080, 60),
            Red::WiFi { mbps: 72 },
        );
        let r = por_defecto(&e);
        assert_eq!(r.resolucion_local, P720);
        assert_eq!(r.limite, Limite::WiFi { mbps: 72 });
        // Velocidad desconocida: no se baja.
        let e = equipo(
            None,
            HEVC_10,
            16,
            16,
            pantalla(1920, 1080, 60),
            Red::WiFi { mbps: 0 },
        );
        assert_eq!(por_defecto(&e).resolucion_local, P1080);
    }

    #[test]
    fn pantallas_raras() {
        let res = |ancho, alto| {
            por_defecto(&equipo(
                None,
                HEVC_8,
                8,
                8,
                pantalla(ancho, alto, 60),
                CABLE,
            ))
            .resolucion_local
        };
        // 5:4: el video ocupa 1280×720.
        assert_eq!(res(1280, 1024), P720);
        // 16:10 de 900 líneas: el video ocupa 810, mejor bajar 1080p.
        assert_eq!(res(1440, 900), P1080);
        assert_eq!(res(1280, 800), P720);
        assert_eq!(res(1024, 600), P540);
    }

    #[test]
    fn poca_memoria() {
        let e = equipo(None, HEVC_8, 8, 2, pantalla(1920, 1080, 60), CABLE);
        let r = por_defecto(&e);
        assert_eq!(r.resolucion_local, P720);
        assert_eq!(r.limite, Limite::Memoria { mib: 2048 });
    }

    /// Sin GPU (máquina virtual, adaptador básico): decide el procesador, y con H.264.
    #[test]
    fn sin_gpu_decide_el_procesador() {
        let res = |hilos| {
            por_defecto(&equipo(
                None,
                Decodifica::default(),
                hilos,
                16,
                pantalla(1920, 1080, 60),
                CABLE,
            ))
        };
        let r = res(16);
        assert_eq!((r.resolucion_local, r.codec_local), (P1080, Codec::H264));
        assert_eq!(res(8).resolucion_local, P1080);
        assert_eq!(res(4).resolucion_local, P720);
        assert_eq!(res(4).limite, Limite::Procesador { hilos: 4 });
    }

    /// H.264 por la GPU pero HEVC solo por el procesador: H.264.
    #[test]
    fn prefiere_lo_que_hace_la_gpu() {
        let e = equipo(None, SOLO_H264, 32, 16, pantalla(1920, 1080, 60), CABLE);
        let r = por_defecto(&e);
        assert_eq!((r.codec_local, r.por_gpu), (Codec::H264, true));
    }

    #[test]
    fn hdr_se_respeta_solo_si_la_gpu_puede() {
        let actual = Actual {
            codec_local: Codec::H265Hdr,
            codec_remoto: Codec::H265,
            ..Actual::default()
        };
        let e = equipo(None, HEVC_10, 8, 16, pantalla(3840, 2160, 60), CABLE);
        let r = recomendar(&e, &actual);
        assert_eq!(
            (r.codec_local, r.codec_remoto),
            (Codec::H265Hdr, Codec::H265)
        );
        let e = equipo(None, HEVC_8, 8, 16, pantalla(3840, 2160, 60), CABLE);
        assert_eq!(recomendar(&e, &actual).codec_local, Codec::H265);
        // Nunca se elige solo.
        let e = equipo(None, HEVC_10, 8, 16, pantalla(3840, 2160, 60), CABLE);
        assert_eq!(por_defecto(&e).codec_local, Codec::H265);
    }

    #[test]
    fn remoto_y_ps4_respetan_1080_si_se_puede() {
        let actual = Actual {
            resolucion_remota: P1080,
            resolucion_ps4_local: P1080,
            resolucion_ps4_remota: P720,
            ..Actual::default()
        };
        let fuerte = equipo(None, HEVC_8, 8, 16, pantalla(1920, 1080, 60), CABLE);
        let r = recomendar(&fuerte, &actual);
        assert_eq!(
            (
                r.resolucion_remota,
                r.resolucion_ps4_local,
                r.resolucion_ps4_remota
            ),
            (P1080, P1080, P720)
        );
        let chico = equipo(None, HEVC_8, 8, 16, pantalla(1366, 768, 60), CABLE);
        let r = recomendar(&chico, &actual);
        assert_eq!((r.resolucion_remota, r.resolucion_ps4_local), (P720, P720));
    }

    #[test]
    fn subtitulos_con_whisper_en_la_gpu() {
        let mut e = equipo(None, HEVC_8, 4, 8, pantalla(1920, 1080, 60), CABLE);
        assert_eq!(por_defecto(&e).subtitulos, Some(false));
        e.whisper_gpu = true;
        assert_eq!(por_defecto(&e).subtitulos, None);
        e.whisper_gpu = false;
        e.hilos = 8;
        assert_eq!(por_defecto(&e).subtitulos, None);
    }

    fn ajustes() -> Settings {
        let base = std::env::temp_dir().join(format!(
            "chiaki-equipo-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&base).unwrap();
        Settings::open_at(chiaki_settings::settings::SettingsPaths {
            settings: base.join("settings.ini"),
            default_settings: base.join("settings.ini"),
            placebo: base.join("placebo_render_params.ini"),
            base,
        })
        .unwrap()
    }

    fn portatil_768() -> Recomendacion {
        let mut e = equipo(
            gpu("AMD Radeon(TM) Graphics", Fabricante::Amd),
            HEVC_8,
            4,
            8,
            pantalla(1366, 768, 60),
            CABLE,
        );
        e.whisper_gpu = false;
        por_defecto(&e)
    }

    #[test]
    fn al_abrir_solo_rellena_lo_que_falta() {
        let mut s = ajustes();
        assert!(faltan(&s));
        // El usuario ya eligió 1080p en casa: no se toca.
        s.set_resolution_local_ps5(P1080);
        let cambios = aplicar(&mut s, &portatil_768(), false);
        assert_eq!(s.resolution_local_ps5(), P1080);
        assert!(!cambios.iter().any(|c| matches!(c, Cambio::Resolucion(_))));
        // Lo demás sí.
        assert!(s.amd_vsr_enabled());
        assert!(!s.plus_subtitulos());
        assert!(cambios.contains(&Cambio::AmdSr(true)));
        assert!(cambios.contains(&Cambio::Subtitulos(false)));
        // Igual que el valor por defecto: se guarda, pero no cuenta como cambio.
        assert_eq!(s.codec_local_ps5(), Codec::H265);
        assert!(!cambios.iter().any(|c| matches!(c, Cambio::Codec(_))));
        // Ya no falta nada: la próxima vez no se mira el PC.
        assert!(!faltan(&s));
        assert!(aplicar(&mut s, &portatil_768(), false).is_empty());
    }

    #[test]
    fn el_bitrate_vuelve_a_automatico_solo_si_cambia_la_resolucion() {
        let mut s = ajustes();
        s.set_resolution_local_ps5(P1080);
        s.set_bitrate_local_ps5(30_000);
        s.set_resolution_remote_ps5(P720);
        s.set_bitrate_remote_ps5(8_000);
        aplicar(&mut s, &portatil_768(), true);
        // 1080p → 720p: automático.
        assert_eq!(s.bitrate_local_ps5(), 0);
        // El remoto ya estaba en 720p: se queda el que eligió.
        assert_eq!(s.bitrate_remote_ps5(), 8_000);
    }

    #[test]
    fn el_boton_aplica_todo() {
        let mut s = ajustes();
        s.set_resolution_local_ps5(P1080);
        s.set_amd_vsr_enabled(false);
        let cambios = aplicar(&mut s, &portatil_768(), true);
        assert_eq!(s.resolution_local_ps5(), P720);
        assert!(cambios.contains(&Cambio::Resolucion(P720)));
        assert!(s.amd_vsr_enabled());
        // Segunda vez: nada que cambiar.
        assert!(aplicar(&mut s, &portatil_768(), true).is_empty());
    }

    #[test]
    fn subtitulos_sin_recomendacion_quedan_como_estaban() {
        let mut s = ajustes();
        s.set_plus_subtitulos(false);
        let e = equipo(None, HEVC_8, 16, 16, pantalla(1920, 1080, 60), CABLE);
        let cambios = aplicar(&mut s, &por_defecto(&e), true);
        assert!(!s.plus_subtitulos());
        assert!(!cambios.iter().any(|c| matches!(c, Cambio::Subtitulos(_))));
    }
}
